use super::*;
use domain::messaging::{Account, Action, Operation, Outcome, Primary};

pub(super) async fn private_account(
    env: &Env,
    path: &str,
    body: &impl serde::Serialize,
) -> Result<Response> {
    if env.durable_object("IDENTITY_DB").is_ok() {
        return identity::private(env, path, serde_json::to_value(body)?).await;
    }
    #[cfg(not(feature = "local-fixtures"))]
    {
        reply(Err(Error::Storage))
    }
    #[cfg(feature = "local-fixtures")]
    {
        let mut init = RequestInit::new();
        init.with_method(Method::Post)
            .with_body(Some(serde_json::to_string(body)?.into()));
        let mut req = Request::new_with_init(&format!("https://accounts.internal/{path}"), &init)?;
        req.headers_mut()?.set("Content-Type", "application/json")?;
        env.service("ACCOUNTS")?.fetch_request(req).await
    }
}
pub(super) async fn handle(env: &Env, mut req: SchoolRequest) -> Result<Response> {
    let action = match edaya_http::messaging::action(&req.method, &req.path, req.body.take()) {
        Ok(a) => a,
        Err(e) => return reply(Err(e)),
    };
    let school = env
        .durable_object("SCHOOLS")?
        .get_by_name(req.school.as_str())?;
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
        domain::communications::Method::Sms => domain::messaging::Method::Sms,
        domain::communications::Method::Whatsapp => domain::messaging::Method::Whatsapp,
    };
    primary.methods = methods.allowed.into_iter().map(from_policy).collect();
    primary.default_method = methods.default.map(from_policy);
    let platform = env.durable_object("PLATFORM")?.get_by_name("platform")?;
    let input = PlatformRequest {
        method: "POST".into(),
        path: "internal-preferences".into(),
        principal: req.principal,
        body: serde_json::to_value(Operation {
            account,
            primary,
            action,
        })?,
    };
    let mut res = internal(platform, serde_json::to_string(&input)?).await?;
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
