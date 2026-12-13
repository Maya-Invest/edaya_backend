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
        env.durable_object("PLATFORM")?.get_by_name("platform")?,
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
        .get_by_name(plan.school.as_str())?;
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
        .get_by_name(req.school.as_str())?;
    let response = internal(school, serde_json::to_string(&req)?).await?;
    if response.status_code() == 200 {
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
