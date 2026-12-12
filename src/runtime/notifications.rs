use super::*;
use domain::{
    dispatch::{Acknowledgment, Contacts, Send},
    messaging::Account,
};
use edaya_application::dispatch::{self, Queue};

async fn resolve(env: &Env, a: &Account) -> Result<Contacts> {
    let input = PlatformRequest {
        path: "internal-notification-policy".into(),
        method: "POST".into(),
        principal: domain::Principal {
            subject: a.subject_id.clone(),
            assurance: domain::Assurance::Verified,
            teacher_scope: None,
        },
        body: serde_json::to_value(a)?,
    };
    let platform = env.durable_object("PLATFORM")?.get_by_name("platform")?;
    let mut res = internal(platform, serde_json::to_string(&input)?).await?;
    if res.status_code() != 200 {
        return Err(worker::Error::RustError(
            "Notification policy unavailable".into(),
        ));
    }
    let (policy, preferences) = res
        .json::<(
            domain::platform::Effective,
            Option<domain::messaging::Settings>,
        )>()
        .await?;
    let primary = if policy.active {
        let mut res = messaging::private_account(env, "primary", a).await?;
        if res.status_code() != 200 {
            return Err(worker::Error::RustError("Account unavailable".into()));
        }
        res.json().await?
    } else {
        Default::default()
    };
    Ok(Contacts {
        policy,
        preferences,
        primary,
    })
}
async fn deliver(env: &Env, v: &Send) -> Result<Acknowledgment> {
    #[cfg(feature = "local-fixtures")]
    if env.durable_object("IDENTITY_DB").is_err() {
        return reference(env, v).await;
    }
    providers::deliver(env, v).await
}
#[cfg(feature = "local-fixtures")]
async fn reference(env: &Env, v: &Send) -> Result<Acknowledgment> {
    let mut init = RequestInit::new();
    init.with_method(Method::Post)
        .with_body(Some(serde_json::to_string(v)?.into()));
    let mut req = Request::new_with_init("https://notifications.internal/deliver", &init)?;
    req.headers_mut()?.set("Content-Type", "application/json")?;
    let mut res = env.service("NOTIFICATIONS")?.fetch_request(req).await?;
    // Retry requires the provider to explicitly confirm it did not accept the message.
    if res.status_code() != 200 {
        return Ok(Acknowledgment::Uncertain);
    }
    res.json().await
}

pub(super) async fn advance(env: &Env, state: &State, school: &SchoolId) -> Result<()> {
    if !providers::available(env, "NOTIFICATIONS") {
        return Ok(());
    }
    for _ in 0..8 {
        let next = Store::open(Driver(state.storage().sql()), school)
            .and_then(|r| r.next_delivery())
            .map_err(|_| worker::Error::RustError("Notification lookup failed".into()))?;
        let Some(next) = next else { return Ok(()) };
        if let Some(at) = next.at
            && at > now()
        {
            return wake_before(state, (at - now()).num_milliseconds().max(1)).await;
        }
        let contacts = resolve(env, &next.account).await?;
        let id = school.clone();
        let mut claim = transact(state, move |db| {
            let item = dispatch::reserve(&Store::open(db, &id)?, next, contacts, now())?;
            serde_json::to_value(item).map_err(|_| Error::Storage)
        })
        .await?;
        if claim.status_code() != 200 {
            return wake_before(state, 30000).await;
        }
        let Some(send) = claim.json::<Option<Send>>().await? else {
            continue;
        };
        wake_before(state, 61000).await?;
        let outcome = deliver(env, &send)
            .await
            .unwrap_or(Acknowledgment::Uncertain);
        let id = school.clone();
        let done = transact(state, move |db| {
            dispatch::finish(&Store::open(db, &id)?, &send, outcome, now())?;
            Ok(Value::Null)
        })
        .await?;
        if done.status_code() != 200 {
            return wake_before(state, 30000).await;
        }
    }
    wake_before(state, 100).await
}
pub(super) fn methods(env: &Env) -> domain::communications::DeliveryMethods {
    let mut configured: domain::communications::DeliveryMethods = var(env, "EDAYA_PHONE_METHODS")
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    configured.email = providers::available(env, "PROFILE_MAIL");
    if !configured.email {
        configured.invitation.clear()
    }
    if !providers::available(env, "NOTIFICATIONS") {
        configured.business.clear()
    }
    configured
}
pub(super) fn has_adapter(env: &Env, req: &SchoolRequest) -> bool {
    req.method == "POST"
        && match req.path.as_str() {
            "/core/queries/get-school-notification-configuration" => true,
            "/core/queries/get-notification-template-preview" => {
                req.body["channel"] != "inbox"
                    && !(req.body["channel"] == "push" && req.body["event"] == "account_invitation")
            }
            _ => false,
        }
        && providers::available(env, "NOTIFICATIONS")
}
pub(super) async fn inspect(env: &Env, mut req: SchoolRequest) -> Result<Response> {
    let query = req.path.ends_with("preview");
    if query {
        req.path = "internal-preview-context".into();
    }
    let stub = env
        .durable_object("SCHOOLS")?
        .get_by_name(req.school.as_str())?;
    let mut checked = internal(stub, serde_json::to_string(&req)?).await?;
    if checked.status_code() != 200 {
        return Ok(checked);
    }
    // Authorization and sample selection use the same transaction as the school settings.
    let mut context = checked.json::<Value>().await?;
    let data = if env.durable_object("IDENTITY_DB").is_ok() {
        providers::preview(env, if query { Some(&context) } else { None })?
    } else {
        #[cfg(not(feature = "local-fixtures"))]
        {
            return reply(Err(Error::Storage));
        }
        #[cfg(feature = "local-fixtures")]
        {
            let mut init = RequestInit::new();
            init.with_method(Method::Post).with_body(Some(
                if query {
                    serde_json::to_string(&context)?
                } else {
                    "{}".into()
                }
                .into(),
            ));
            let action = if query { "preview" } else { "availability" };
            let mut request =
                Request::new_with_init(&format!("https://notifications.internal/{action}"), &init)?;
            request
                .headers_mut()?
                .set("Content-Type", "application/json")?;
            let mut res = env.service("NOTIFICATIONS")?.fetch_request(request).await?;
            if res.status_code() != 200 {
                return reply(Err(Error::Storage));
            }
            res.json::<Value>().await?
        }
    };
    if !query {
        if !data["adapters"].is_array() || !data["whatsappVariants"].is_array() {
            return reply(Err(Error::Storage));
        }
        context["availability"] = data;
        return reply(Ok(context));
    }
    let mut result = context["input"].take();
    match data["available"].as_bool() {
        Some(true) if data["content"].is_object() => result["content"] = data["content"].clone(),
        Some(false) if data["reason"].is_string() => result["reason"] = data["reason"].clone(),
        _ => return reply(Err(Error::Storage)),
    }
    result["available"] = data["available"].clone();
    reply(Ok(result))
}
