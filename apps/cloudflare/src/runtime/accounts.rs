use super::messaging::private_account;
use super::*;
use edaya_platform::domain::operators::accounts::{Diagnostics, Prepared, Revoked};

async fn linked(
    env: &Env,
    principal: &domain::Principal,
    subject: &domain::SubjectId,
) -> Result<Vec<SchoolId>> {
    let input = PlatformRequest {
        method: "GET".into(),
        path: "internal-account-candidates".into(),
        principal: principal.clone(),
        body: serde_json::to_value(subject)?,
    };
    let index = env
        .durable_object("PLATFORM")?
        .get_by_name(&Key::Platform.name())?;
    let mut response = internal(index, serde_json::to_string(&input)?).await?;
    let mut linked = vec![];
    for school in response.json::<Vec<SchoolId>>().await? {
        let req = SchoolRequest {
            policy: None,
            method: "GET".into(),
            path: "internal-account-linked".into(),
            principal: principal.clone(),
            school: school.clone(),
            year: None,
            kind: None,
            actor: None,
            body: serde_json::to_value(subject)?,
        };
        let stub = env
            .durable_object("SCHOOLS")?
            .get_by_name(&Key::School(school.as_str().to_owned()).name())?;
        let mut facts = internal(stub, serde_json::to_string(&req)?).await?;
        if facts.status_code() != 403 && facts.json::<bool>().await? {
            linked.push(school)
        }
    }
    Ok(linked)
}
pub(super) async fn handle(env: &Env, mut req: PlatformRequest) -> Result<Response> {
    let stub = env
        .durable_object("PLATFORM")?
        .get_by_name(&Key::Platform.name())?;
    let mut auth = internal(stub, serde_json::to_string(&req)?).await?;
    if auth.status_code() != 200 {
        return Ok(auth);
    }
    match auth.json::<Prepared>().await? {
        Prepared::Completed(prior) => reply(Ok(serde_json::to_value(prior)?)),
        Prepared::Create(q) => {
            let mut res =
                private_account(env, "inspect", &serde_json::json!({"email":q.email})).await?;
            if res.status_code() != 200 {
                return reply(Err(Error::Storage));
            }
            let account = res.json::<Option<Diagnostics>>().await?;
            req.path = "internal-finish-operator".into();
            req.body = serde_json::to_value((q, account))?;
            let stub = env
                .durable_object("PLATFORM")?
                .get_by_name(&Key::Platform.name())?;
            internal(stub, serde_json::to_string(&req)?).await
        }
        Prepared::Lookup(q) => {
            let mut res = private_account(env, "inspect", &q).await?;
            if res.status_code() != 200 {
                return reply(Err(Error::Storage));
            }
            let mut result = res.json::<Option<Diagnostics>>().await?;
            if let Some(row) = result.as_mut() {
                row.linked_school_ids = linked(env, &req.principal, &row.subject_id).await?;
            }
            req.path = "internal-finish-inspection".into();
            req.body = serde_json::to_value((q, result))?;
            let stub = env
                .durable_object("PLATFORM")?
                .get_by_name(&Key::Platform.name())?;
            internal(stub, serde_json::to_string(&req)?).await
        }
        Prepared::Revoke { command, operator } => {
            let mut res = private_account(
                env,
                "revoke",
                &serde_json::json!({"command":command,"operator":operator}),
            )
            .await?;
            match res.status_code() {
                200 => reply(Ok(serde_json::to_value(res.json::<Revoked>().await?)?)),
                409 => reply(Err(Error::Conflict(
                    "ACCOUNT_COMMAND_CONFLICT",
                    "Request identity was already used with different input".into(),
                ))),
                _ => reply(Err(Error::Storage)),
            }
        }
    }
}
pub(super) async fn quick_code(env: &Env, req: SchoolRequest) -> Result<Response> {
    let stub = env
        .durable_object("SCHOOLS")?
        .get_by_name(&Key::School(req.school.as_str().to_owned()).name())?;
    let mut prepared = internal(stub, serde_json::to_string(&req)?).await?;
    if prepared.status_code() != 200 {
        return Ok(prepared);
    }
    let validated = prepared
        .json::<domain::access::quick_code::Request>()
        .await?;
    let mut response = private_account(env, "quick-code", &validated).await?;
    if !matches!(response.status_code(), 200 | 409) {
        return reply(Err(Error::Storage));
    }
    let status = response.status_code();
    let data = response.json::<Value>().await?;
    Ok(reply(Ok(data))?.with_status(status))
}
pub(super) async fn privileged(env: &Env, p: &domain::Principal) -> Result<bool> {
    let req = PlatformRequest {
        path: "internal-account-privileges".into(),
        method: "GET".into(),
        principal: p.clone(),
        body: Value::Null,
    };
    let stub = env
        .durable_object("PLATFORM")?
        .get_by_name(&Key::Platform.name())?;
    let mut res = internal(stub, serde_json::to_string(&req)?).await?;
    if res.status_code() != 200 {
        return Err(worker::Error::RustError(
            "Could not resolve privileged access".into(),
        ));
    }
    res.json().await
}
pub(super) async fn check_schools(
    env: &Env,
    p: domain::Principal,
    check: Option<Vec<SchoolId>>,
) -> Result<Response> {
    let Some(schools) = check else {
        return reply(Ok(Value::Bool(true)));
    };
    for school in schools {
        let stub = env
            .durable_object("SCHOOLS")?
            .get_by_name(&Key::School(school.as_str().to_owned()).name())?;
        let req = SchoolRequest {
            school,
            principal: p.clone(),
            actor: None,
            kind: None,
            year: None,
            policy: None,
            method: "GET".into(),
            path: "internal-school-privileges".into(),
            body: Value::Null,
        };
        let mut res = internal(stub, serde_json::to_string(&req)?).await?;
        match res.status_code() {
            200 => {
                if res.json::<bool>().await? {
                    return reply(Ok(Value::Bool(true)));
                }
            }
            403 => continue,
            _ => return reply(Err(Error::Storage)),
        }
    }
    reply(Ok(Value::Bool(false)))
}
