use super::*;
use domain::Principal;
use edaya_http::onboarding;
use edaya_platform::domain::{Effective, onboarding::Admission};
use serde_json::json;
async fn platform(env: &Env, p: &Principal, path: &str, body: Value) -> Result<Response> {
    let req = PlatformRequest {
        method: "POST".into(),
        principal: p.clone(),
        path: path.into(),
        body,
    };
    internal(
        env.durable_object("PLATFORM")?
            .get_by_name(&Key::Platform.name())?,
        serde_json::to_string(&req)?,
    )
    .await
}
pub(super) async fn create(
    env: &Env,
    req: &Request,
    principal: Principal,
    body: Value,
) -> Result<Response> {
    if env
        .var("REQUIRE_PRIVILEGED_TOTP")
        .is_ok_and(|s| s.to_string() == "true")
        && principal.assurance != domain::Assurance::Strong
    {
        return reply(Err(Error::Forbidden));
    }
    let submission = match onboarding::submission(&req.path(), body) {
        Ok(v) => v,
        Err(e) => return reply(Err(e)),
    };
    let selected = if header(req, "X-Actor-Kind").as_deref() == Some("staff") {
        header(req, "X-School-Id")
    } else {
        None
    };
    let mut primary =
        messaging::private_account(env, "primary", &json!({"subjectId":principal.subject})).await?;
    if primary.status_code() != 200 {
        return reply(Err(Error::Storage));
    }
    let account: domain::notifications::messaging::Primary = primary.json().await?;
    let mut admission=platform(env,&principal,"internal-admission",json!({"email":account.email,"command":submission.command,"selected":selected,"digest":submission.digest})).await?;
    if admission.status_code() != 200 {
        return Ok(admission);
    }
    let (plan, policy): (Admission, Box<Effective>) = admission.json().await?;
    let input = SchoolRequest {
        principal: principal.clone(),
        method: "POST".into(),
        path: "internal-provision".into(),
        policy: Some(policy),
        school: plan.school.clone(),
        kind: None,
        actor: None,
        year: None,
        body: json!([plan, submission]),
    };
    let school = env
        .durable_object("SCHOOLS")?
        .get_by_name(&Key::School(plan.school.as_str().to_owned()).name())?;
    let mut response = internal(school, serde_json::to_string(&input)?).await?;
    if response.status_code() != 200 {
        // A rejection from the transaction proves rollback. A transport failure
        // leaves the reservation intact for the original request to recover.
        if !plan.existing && response.status_code() < 500 {
            let release = platform(env, &principal, "internal-release-school", json!(plan)).await?;
            if release.status_code() != 200 {
                return Ok(release);
            }
        }
        return Ok(response);
    }
    let created: Value = response.json().await?;
    if !plan.existing {
        prime(env, &plan.school).await?;
    }
    platform(
        env,
        &principal,
        "internal-publish-school",
        json!([plan, created]),
    )
    .await
}
pub(super) async fn complete(env: &Env, req: SchoolRequest) -> Result<Response> {
    let school = env
        .durable_object("SCHOOLS")?
        .get_by_name(&Key::School(req.school.as_str().to_owned()).name())?;
    let response = internal(school, serde_json::to_string(&req)?).await?;
    if response.status_code() == 200 {
        prime(env, &req.school).await?;
        let saved = platform(
            env,
            &req.principal,
            "internal-wizard-completed",
            json!(req.school),
        )
        .await?;
        if saved.status_code() != 200 {
            return Ok(saved);
        }
    }
    Ok(response)
}

/// School's existing provisioning receipt contains the normalized submission
/// and the year rows. Each child independently records its readiness. A lost
/// response can repeat this entire pass with the same reservation.
async fn prime(env: &Env, school: &SchoolId) -> Result<()> {
    use partition::Command;
    let id = school.as_str().to_owned();
    let mut response = partition::send(env, Key::School(id.clone()), Command::Manifest).await?;
    if response.status_code() != 200 {
        return Err(dispatch::unavailable());
    }
    let targets: Vec<YearManifest> = response.json().await?;
    let mut jobs = futures_util::stream::iter(targets)
        .map(|manifest| {
            let key = Key::SchoolYear(id.clone(), manifest.year.clone());
            async move {
                let response = partition::send(env, key, Command::Prime(manifest)).await?;
                if response.status_code() != 200 {
                    return Err(dispatch::unavailable());
                }
                Ok(())
            }
        })
        .buffered(3);
    while let Some(result) = jobs.next().await {
        result?
    }
    Ok(())
}

#[derive(Clone, serde::Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct YearManifest {
    year: String,
    classes: u64,
    periods: u64,
    teachers: u64,
    offerings: u64,
}
pub(super) fn manifest(db: &impl Sql, key: &Key) -> domain::Result<Vec<YearManifest>> {
    let school = key.school().ok_or(Error::Forbidden)?;
    Store::open(db, &SchoolId::new(school)?)?;
    let year = match key {
        Key::School(_) => "",
        Key::SchoolYear(_, year) => year,
        _ => return Err(Error::Forbidden),
    };
    db.documents("SELECT json_object('year',y.id,
        'classes',(SELECT count(*) FROM classes WHERE year=y.id),
        'periods',(SELECT count(*) FROM academic_periods WHERE year=y.id),
        'teachers',(SELECT count(*) FROM teacher_assignments WHERE year=y.id),
        'offerings',(SELECT count(*) FROM class_subjects s JOIN classes c ON c.id=s.class WHERE c.year=y.id)) AS doc
        FROM years y WHERE ?1='' OR y.id=?1 ORDER BY y.id",&[year])?.iter().map(|row|serde_json::from_str(row).map_err(|_|Error::Storage)).collect()
}
pub(super) async fn install(
    state: &State,
    env: &Env,
    key: Key,
    expected: YearManifest,
) -> Result<Response> {
    use edaya_sqlite::partition::{Decision, Partition};
    let Key::SchoolYear(id, year) = &key else {
        return reply(Err(Error::Forbidden));
    };
    if &expected.year != year {
        return reply(Err(Error::Forbidden));
    }
    let lease = access::get(state, env, Key::School(id.clone()), "school").await?;
    transact(state, move |db| {
        access::check(&db, &lease.ticket)?;
        let actual = manifest(&db, &key)?;
        if actual.as_slice() != std::slice::from_ref(&expected) {
            return Err(Error::Storage);
        }
        let repo = Partition::open(&db, &key)?;
        let digest = edaya_identity::services::crypto::sha(json!(expected).to_string());
        let op = format!("provision/{digest}");
        repo.prepare(&op, &digest, &Value::Null)?;
        repo.decide(&op, &digest, Decision::Commit, &json!(expected))?;
        Ok(Value::Null)
    })
    .await
}
