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
use super::remote::{Failure, Remote, checked, respond};
use edaya_application::onboarding::{self as flow, ProvisionFailure, Submission};
use edaya_school::domain::onboarding::Created;

struct Gateway<'a>(&'a Env, bool);
impl flow::SchoolProvisioning for Gateway<'_> {
    type Failure = Failure;
    type Published = Response;
    fn require_strong(&self) -> bool {
        self.1
    }
    async fn primary_email(&mut self, p: &Principal) -> Remote<Option<String>> {
        let mut response =
            messaging::private_account(self.0, "primary", &json!({"subjectId":p.subject})).await?;
        if response.status_code() != 200 {
            return Err(Error::Storage.into());
        }
        Ok(response
            .json::<domain::notifications::messaging::Primary>()
            .await?
            .email)
    }
    async fn reserve(
        &mut self,
        p: &Principal,
        email: Option<String>,
        selected: Option<&str>,
        input: &Submission,
    ) -> Remote<(Admission, Box<Effective>)> {
        let body = json!({"email":email,"command":input.command,"selected":selected,"digest":input.digest});
        Ok(
            checked(platform(self.0, p, "internal-admission", body).await?)?
                .json()
                .await?,
        )
    }
    async fn provision(
        &mut self,
        p: &Principal,
        plan: &Admission,
        policy: Box<Effective>,
        submission: Submission,
    ) -> std::result::Result<Created, ProvisionFailure<Failure>> {
        let request = SchoolRequest {
            principal: p.clone(),
            method: "POST".into(),
            path: "internal-provision".into(),
            policy: Some(policy),
            school: plan.school.clone(),
            kind: None,
            actor: None,
            year: None,
            body: json!([plan, submission]),
        };
        let response = send_school(self.0, &request)
            .await
            .map_err(|e| ProvisionFailure::Unknown(e.into()))?;
        let mut response = checked(response).map_err(Failure::provision)?;
        response
            .json()
            .await
            .map_err(|e| ProvisionFailure::Unknown(e.into()))
    }
    async fn release(&mut self, p: &Principal, plan: &Admission) -> Remote<()> {
        checked(platform(self.0, p, "internal-release-school", json!(plan)).await?)?;
        Ok(())
    }
    async fn ensure_ready(&mut self, school: &SchoolId) -> Remote<()> {
        Ok(prime(self.0, school).await?)
    }
    async fn publish(
        &mut self,
        p: &Principal,
        plan: Admission,
        created: Created,
    ) -> Remote<Response> {
        checked(platform(self.0, p, "internal-publish-school", json!([plan, created])).await?)
    }
}

async fn send_school(env: &Env, req: &SchoolRequest) -> Result<Response> {
    let stub = env
        .durable_object("SCHOOLS")?
        .get_by_name(&Key::School(req.school.as_str().to_owned()).name())?;
    internal(stub, serde_json::to_string(req)?).await
}

pub(super) async fn create(
    env: &Env,
    req: &Request,
    principal: Principal,
    body: Value,
) -> Result<Response> {
    let strong = env
        .var("REQUIRE_PRIVILEGED_TOTP")
        .is_ok_and(|s| s.to_string() == "true");
    if let Err(e) = flow::check_assurance(&principal, strong) {
        return reply(Err(e));
    }
    let submission = match onboarding::submission(&req.path(), body) {
        Ok(v) => v,
        Err(e) => return reply(Err(e)),
    };
    let selected = flow::selected_school(
        header(req, "X-Actor-Kind").as_deref(),
        header(req, "X-School-Id"),
    );
    respond(
        flow::create(
            &mut Gateway(env, strong),
            &principal,
            selected.as_deref(),
            submission,
        )
        .await,
    )
}

struct Wizard<'a> {
    env: &'a Env,
    req: SchoolRequest,
}
impl flow::Wizard for Wizard<'_> {
    type Status = Response;
    type Failure = Failure;
    async fn complete_local(&mut self) -> Remote<Response> {
        checked(send_school(self.env, &self.req).await?)
    }
    async fn ensure_ready(&mut self) -> Remote<()> {
        Ok(prime(self.env, &self.req.school).await?)
    }
    async fn project_completion(&mut self) -> Remote<()> {
        checked(
            platform(
                self.env,
                &self.req.principal,
                "internal-wizard-completed",
                json!(self.req.school),
            )
            .await?,
        )?;
        Ok(())
    }
}
pub(super) async fn complete(env: &Env, req: SchoolRequest) -> Result<Response> {
    respond(flow::complete(&mut Wizard { env, req }).await)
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
