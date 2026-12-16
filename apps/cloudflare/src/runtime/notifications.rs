use super::*;
use domain::notifications::{
    dispatch::{Acknowledgment, Contacts, Send},
    messaging::Account,
};
use edaya_school::services::notifications::dispatch as delivery;

async fn resolve(
    env: &Env,
    a: &Account,
    policy: edaya_platform::domain::Effective,
) -> Result<Contacts> {
    let mut response = partition::send(
        env,
        Key::Account(a.subject_id.as_str().to_owned()),
        partition::Command::Preferences(serde_json::to_value(a)?),
    )
    .await?;
    if response.status_code() != 200 {
        return Err(dispatch::unavailable());
    }
    let preferences = response.json().await?;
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
pub(super) async fn handle(state: &State, env: &Env, mut req: Request) -> Result<Response> {
    let Some(Key::SchoolNotifications(school)) = partition::key(state) else {
        return Err(dispatch::unavailable());
    };
    let key = Key::SchoolNotifications(school.clone());
    let school = SchoolId::new(&school).map_err(|_| dispatch::unavailable())?;
    let id = school.clone();
    let guard = Driver(state.storage().sql());
    // A receipt records a completed external attempt. Match its delivery
    // and attempt IDs even if the school lease expired during provider I/O.
    if req.path() == dispatch::FINISH {
        let receipt: Receipt = req.json().await?;
        let changed = edaya_sqlite_do::transaction(state, move |db| {
            let log = edaya_sqlite::partition::Partition::open(&guard, &key)?;
            log.start_changes()?;
            let changed = delivery::finish_attempt(
                &Store::open(db, &id)?,
                &id,
                &receipt.delivery_id,
                &receipt.attempt_id,
                receipt.outcome,
                now(),
            )?;
            log.publish_changes(now().timestamp_millis())?;
            Ok(changed)
        })
        .await
        .map_err(|_| dispatch::unavailable())?;
        if changed {
            partition::flush(state, env).await?;
            dispatch::signal(env, state, Some(&school)).await?;
            wake_before(state, 1000).await?;
        }
        return Response::empty();
    }
    let reference = access::get(
        state,
        env,
        Key::School(school.as_str().to_owned()),
        "school",
    )
    .await?;
    if req.path() == dispatch::RECOVER {
        dispatch::signal(env, state, Some(&school)).await?;
        return Response::empty();
    }
    let ticket: String = req.json().await?;
    let candidate = Store::open(Driver(state.storage().sql()), &id)
        .and_then(|repo| repo.delivery_candidate(&ticket, now()))
        .map_err(|_| dispatch::unavailable())?;
    let Some(candidate) = candidate else {
        return Response::from_json(&Value::Null);
    };
    let policy = access::get(state, env, Key::Platform, "policy").await?;
    let contacts = resolve(
        env,
        &candidate.account,
        serde_json::from_value(policy.payload)?,
    )
    .await?;
    // An interrupted provider call must be classified as uncertain after expiry.
    wake_before(state, 61_000).await?;
    let send = edaya_sqlite_do::transaction(state, move |db| {
        access::check(&db, &reference.ticket)?;
        access::check(&db, &policy.ticket)?;
        let log = edaya_sqlite::partition::Partition::open(&guard, &key)?;
        log.start_changes()?;
        let send = delivery::reserve(&Store::open(db, &id)?, candidate, contacts, now())?;
        log.publish_changes(now().timestamp_millis())?;
        Ok(send)
    })
    .await
    .map_err(|_| dispatch::unavailable())?;
    if send.is_none() {
        wake_before(state, 1000).await?;
        // Suppressed attempts have no later provider receipt to flush them.
        partition::flush(state, env).await?;
    }
    Response::from_json(&send)
}

pub(super) async fn deliver(
    env: &Env,
    school: &SchoolId,
    send: Option<Send>,
) -> Result<&'static str> {
    let Some(send) = send else { return Ok("stale") };
    let outcome = match dispatch::pace(env, &send.method, &send.attempt_id).await {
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
        .get_by_name(&Key::School(req.school.as_str().to_owned()).name())?;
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
