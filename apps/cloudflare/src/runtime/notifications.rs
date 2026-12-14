use super::*;
use domain::notifications::{
    dispatch::{Acknowledgment, Contacts, Send},
    messaging::Account,
};
use edaya_school::services::notifications::dispatch as delivery;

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
            edaya_platform::domain::Effective,
            Option<domain::notifications::messaging::Settings>,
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

#[derive(serde::Serialize, Deserialize)]
struct Receipt {
    delivery_id: String,
    attempt_id: String,
    outcome: Acknowledgment,
}

// Private Durable Object requests. Contacts are resolved outside SQLite and the
// current version, deadline, permissions and devices are checked during reserve.
pub(super) async fn handle(object: &School, mut req: Request) -> Result<Response> {
    let state = &object.state;
    let school = SchoolId::new(&state.id().name().ok_or_else(dispatch::unavailable)?)
        .map_err(|_| dispatch::unavailable())?;
    let id = school.clone();
    if req.path() == dispatch::FINISH {
        let receipt: Receipt = req.json().await?;
        let changed = edaya_sqlite_do::transaction(state, move |db| {
            delivery::finish_attempt(
                &Store::open(db, &id)?,
                &id,
                &receipt.delivery_id,
                &receipt.attempt_id,
                receipt.outcome,
                now(),
            )
        })
        .await
        .map_err(|_| dispatch::unavailable())?;
        if changed {
            dispatch::signal(&object.env, state, Some(&school)).await?;
            wake_before(state, 1000).await?;
        }
        return Response::empty();
    }
    let ticket: String = req.json().await?;
    let candidate = Store::open(Driver(state.storage().sql()), &id)
        .and_then(|repo| repo.delivery_candidate(&ticket, now()))
        .map_err(|_| dispatch::unavailable())?;
    let Some(candidate) = candidate else {
        return Response::from_json(&Value::Null);
    };
    let contacts = resolve(&object.env, &candidate.account).await?;
    // An interrupted provider call must be classified as uncertain after expiry.
    wake_before(state, 61_000).await?;
    let send = edaya_sqlite_do::transaction(state, move |db| {
        delivery::reserve(&Store::open(db, &id)?, candidate, contacts, now())
    })
    .await
    .map_err(|_| dispatch::unavailable())?;
    if send.is_none() {
        wake_before(state, 1000).await?;
    }
    Response::from_json(&send)
}

pub(super) async fn deliver(
    env: &Env,
    school: &SchoolId,
    send: Option<Send>,
) -> Result<&'static str> {
    let Some(send) = send else { return Ok("stale") };
    let outcome = match dispatch::pace(env, &send.method).await {
        Ok(()) => providers::deliver(env, &send)
            .await
            .unwrap_or_else(providers::failure),
        Err(_) => Acknowledgment::Retry,
    };
    let status = match outcome {
        Acknowledgment::Retry => "retry_scheduled",
        Acknowledgment::Uncertain => "uncertain",
        Acknowledgment::Rejected => "rejected",
        _ => "sent",
    };
    let receipt = Receipt {
        delivery_id: send.delivery_id,
        attempt_id: send.attempt_id,
        outcome,
    };
    dispatch::call(env, Some(school), dispatch::FINISH, receipt).await?;
    Ok(status)
}

pub(super) fn methods(env: &Env) -> domain::communications::DeliveryMethods {
    let mut configured: domain::communications::DeliveryMethods = var(env, "EDAYA_PHONE_METHODS")
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    configured.email = providers::available(env);
    if !configured.email {
        configured.invitation.clear()
    }
    if !providers::available(env) {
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
        && providers::available(env)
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
    let data = providers::preview(env, if query { Some(&context) } else { None })?;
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
