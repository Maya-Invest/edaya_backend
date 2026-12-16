use super::*;
use domain::notifications::messaging::{Account, Action, Operation, Outcome, Primary};

pub(super) async fn private_account(
    env: &Env,
    path: &str,
    body: &impl serde::Serialize,
) -> Result<Response> {
    identity::private(env, path, serde_json::to_value(body)?).await
}
pub(super) async fn handle(env: &Env, mut req: SchoolRequest) -> Result<Response> {
    let mut action = match edaya_http::messaging::action(&req.method, &req.path, req.body.take()) {
        Ok(a) => a,
        Err(e) => return reply(Err(e)),
    };
    let school = env
        .durable_object("SCHOOLS")?
        .get_by_name(&Key::School(req.school.as_str().to_owned()).name())?;
    req.path = "internal-messaging-scope".into();
    req.method = "POST".into();
    let mut auth = internal(school, serde_json::to_string(&req)?).await?;
    if auth.status_code() != 200 {
        return Ok(auth);
    }
    let (account, methods): (Account, domain::communications::Methods) = auth.json().await?;
    if account.subject_id != req.principal.subject || account.school_id != req.school {
        return reply(Err(Error::Forbidden));
    }
    let mut primary = if matches!(action, Action::Start(_)) {
        Primary::default()
    } else {
        let mut res = private_account(env, "primary", &account).await?;
        if res.status_code() != 200 {
            return reply(Err(Error::Storage));
        }
        res.json().await?
    };
    let from_policy = |m| match m {
        domain::communications::Method::Sms => domain::notifications::messaging::Method::Sms,
        domain::communications::Method::Whatsapp => {
            domain::notifications::messaging::Method::Whatsapp
        }
    };
    primary.methods = methods.allowed.into_iter().map(from_policy).collect();
    primary.default_method = methods.default.map(from_policy);
    let key = Key::Account(account.subject_id.as_str().into());
    if let Action::Start(start) = &mut action {
        if let Err(e) = start.normalize() {
            return reply(Err(e));
        }
        if !identity::reserve_contact(
            env,
            account.subject_id.as_str(),
            &serde_json::to_value(start.kind)?,
            &start.value,
        )
        .await?
        {
            return reply(Err(Error::Conflict(
                "rate_limited",
                "Please wait before requesting another code".into(),
            )));
        }
    }
    let mut res = partition::send(
        env,
        key,
        partition::Command::Messaging(serde_json::to_value(Operation {
            account,
            primary,
            action,
        })?),
    )
    .await?;
    if res.status_code() != 200 {
        return Ok(res);
    }
    // Contact proofs travel only over a private binding and never enter a client response.
    match res.json::<Outcome>().await? {
        Outcome::Rejected => reply(Err(edaya_http::messaging::rejected())),
        Outcome::Preferences(p) => reply(edaya_http::messaging::settings(p)),
        Outcome::Pending(q) => {
            let sent = private_account(env, "contact-code", &q).await?;
            if sent.status_code() != 204 {
                return reply(Err(Error::Storage));
            }
            reply(edaya_http::messaging::challenge(&q.challenge))
        }
    }
}
