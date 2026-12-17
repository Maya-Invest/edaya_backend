use super::messaging::private_account;
use super::remote::{Failure, Remote, checked, respond};
use super::*;
use edaya_application::access::{self as flow, AccountResult};
use edaya_platform::domain::operators::accounts::{
    CreateOperator, Diagnostics, Inspect, Prepared, Revoke, Revoked,
};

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
    flow::linked_schools(response.json().await?, async |school| {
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
        Ok(facts.status_code() != 403 && facts.json::<bool>().await?)
    })
    .await
}
struct Admin<'a> {
    env: &'a Env,
    req: PlatformRequest,
}
impl Admin<'_> {
    async fn platform(&self) -> Remote<Response> {
        let stub = self
            .env
            .durable_object("PLATFORM")?
            .get_by_name(&Key::Platform.name())?;
        checked(internal(stub, serde_json::to_string(&self.req)?).await?)
    }
}
impl flow::AccountAdministration for Admin<'_> {
    type Error = Failure;
    type Output = Response;
    async fn prepare(&self) -> Remote<Prepared> {
        Ok(self.platform().await?.json().await?)
    }
    async fn lookup(&self, email: &str, request: Option<&str>) -> Remote<Option<Diagnostics>> {
        let mut payload = serde_json::json!({"email":email});
        if let Some(id) = request {
            payload["requestId"] = Value::String(id.into());
        }
        let mut res = private_account(self.env, "inspect", &payload).await?;
        if res.status_code() != 200 {
            return Err(Error::Storage.into());
        }
        Ok(res.json().await?)
    }
    async fn linked(&self, subject: &domain::SubjectId) -> Remote<Vec<SchoolId>> {
        Ok(linked(self.env, &self.req.principal, subject).await?)
    }
    async fn create(
        mut self,
        cmd: CreateOperator,
        account: Option<Diagnostics>,
    ) -> Remote<Response> {
        self.req.path = "internal-finish-operator".into();
        self.req.body = serde_json::to_value((cmd, account))?;
        self.platform().await
    }
    async fn finish(mut self, cmd: Inspect, account: Option<Diagnostics>) -> Remote<Response> {
        self.req.path = "internal-finish-inspection".into();
        self.req.body = serde_json::to_value((cmd, account))?;
        self.platform().await
    }
    async fn revoke(self, command: Revoke, operator: domain::SubjectId) -> Remote<Revoked> {
        let mut res = private_account(
            self.env,
            "revoke",
            &serde_json::json!({"command":command,"operator":operator}),
        )
        .await?;
        match res.status_code() {
            200 => Ok(res.json().await?),
            409 => Err(Error::Conflict(
                "ACCOUNT_COMMAND_CONFLICT",
                "Request identity was already used with different input".into(),
            )
            .into()),
            _ => Err(Error::Storage.into()),
        }
    }
}
pub(super) async fn handle(env: &Env, req: PlatformRequest) -> Result<Response> {
    match flow::administer(Admin { env, req }).await {
        Ok(AccountResult::Completed(prior)) => reply(Ok(serde_json::to_value(prior)?)),
        Ok(AccountResult::Revoked(result)) => reply(Ok(serde_json::to_value(result)?)),
        Ok(AccountResult::Saved(res)) => Ok(res),
        Err(e) => respond(Err(e)),
    }
}
pub(super) async fn quick_code(env: &Env, req: SchoolRequest) -> Result<Response> {
    let stub = env
        .durable_object("SCHOOLS")?
        .get_by_name(&Key::School(req.school.as_str().to_owned()).name())?;
    let outcome = flow::quick_code(
        async || {
            let res = internal(stub, serde_json::to_string(&req)?).await?;
            Ok::<_, Failure>(checked(res)?.json().await?)
        },
        async |validated| {
            let mut response = private_account(env, "quick-code", &validated).await?;
            if !matches!(response.status_code(), 200 | 409) {
                return Err(Error::Storage.into());
            }
            let status = response.status_code();
            let data = response.json::<Value>().await?;
            Ok(reply(Ok(data))?.with_status(status))
        },
    )
    .await;
    respond(outcome)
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
    let result: Remote<bool> = flow::privileged(check, async |school| {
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
            200 => Ok(res.json().await?),
            403 => Ok(false),
            _ => Err(Error::Storage.into()),
        }
    })
    .await;
    match result {
        Ok(allowed) => reply(Ok(Value::Bool(allowed))),
        Err(e) => respond(Err(e)),
    }
}
