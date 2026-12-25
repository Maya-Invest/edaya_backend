use super::*;
use domain::notifications::messaging::{
    Account, Challenge, Operation, Outcome, Primary, Settings, Start,
};

pub(super) async fn private_account(
    env: &Env,
    path: &str,
    body: &impl serde::Serialize,
) -> Result<Response> {
    identity::private(env, path, serde_json::to_value(body)?).await
}
use super::remote::{Failure, Remote, checked, respond};
use edaya_application::messaging::{self as flow, Status};
struct Messaging<'a> {
    env: &'a Env,
    req: SchoolRequest,
}
impl flow::Messaging for Messaging<'_> {
    type Error = Failure;
    async fn scope(&self) -> Remote<(Account, domain::communications::Methods, Settings)> {
        let stub = self
            .env
            .durable_object("SCHOOLS")?
            .get_by_name(&Key::School(self.req.school.as_str().to_owned()).name())?;
        Ok(
            checked(internal(stub, serde_json::to_string(&self.req)?).await?)?
                .json()
                .await?,
        )
    }
    async fn primary(&self, account: &Account) -> Remote<Primary> {
        let mut res = private_account(self.env, "primary", account).await?;
        if res.status_code() != 200 {
            return Err(Error::Storage.into());
        }
        Ok(res.json().await?)
    }
    async fn reserve(&self, account: &Account, start: &Start) -> Remote<bool> {
        Ok(identity::reserve_contact(
            self.env,
            account.subject_id.as_str(),
            &serde_json::to_value(start.kind)?,
            &start.value,
        )
        .await?)
    }
    async fn apply(&self, operation: Operation) -> Remote<Outcome> {
        let key = Key::Account(operation.account.subject_id.as_str().into());
        let command = partition::Command::Messaging(serde_json::to_value(operation)?);
        Ok(checked(partition::send(self.env, key, command).await?)?
            .json()
            .await?)
    }
    async fn deliver(&self, q: &Challenge) -> Remote<()> {
        if private_account(self.env, "contact-code", q)
            .await?
            .status_code()
            != 204
        {
            return Err(Error::Storage.into());
        }
        Ok(())
    }
}
pub(super) async fn handle(env: &Env, mut req: SchoolRequest) -> Result<Response> {
    let action = match edaya_http::messaging::action(&req.method, &req.path, req.body.take()) {
        Ok(a) => a,
        Err(e) => return reply(Err(e)),
    };
    req.path = "internal-messaging-scope".into();
    req.method = "POST".into();
    let host = Messaging { env, req };
    match flow::execute(&host, &host.req.principal.subject, &host.req.school, action).await {
        Ok(Status::Rejected) => reply(Err(edaya_http::messaging::rejected())),
        Ok(Status::Preferences(p)) => reply(edaya_http::messaging::settings(p)),
        Ok(Status::Pending(id)) => reply(edaya_http::messaging::challenge(&id)),
        Err(e) => respond(Err(e)),
    }
}
