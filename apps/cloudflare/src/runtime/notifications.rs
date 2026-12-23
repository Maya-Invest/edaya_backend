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
    edaya_application::delivery::contacts(
        policy,
        async || {
            let mut response = partition::send(
                env,
                Key::Account(a.subject_id.as_str().to_owned()),
                partition::Command::Preferences(serde_json::to_value(a)?),
            )
            .await?;
            if response.status_code() != 200 {
                return Err(dispatch::unavailable());
            }
            response.json().await
        },
        async || {
            let mut res = messaging::private_account(env, "primary", a).await?;
            if res.status_code() != 200 {
                return Err(worker::Error::RustError("Account unavailable".into()));
            }
            res.json().await
        },
    )
    .await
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
    let send = edaya_application::delivery::claim(
        candidate,
        async |account| {
            let policy = access::get(state, env, Key::Platform, "policy").await?;
            let contacts = resolve(env, account, serde_json::from_value(policy.payload)?).await?;
            Ok::<_, worker::Error>((contacts, policy.ticket))
        },
        async |delay| wake_before(state, delay).await,
        async move |candidate, contacts, ticket| {
            edaya_sqlite_do::transaction(state, move |db| {
                access::check(&db, &reference.ticket)?;
                access::check(&db, &ticket)?;
                let log = edaya_sqlite::partition::Partition::open(&guard, &key)?;
                log.start_changes()?;
                let send = delivery::reserve(&Store::open(db, &id)?, candidate, contacts, now())?;
                log.publish_changes(now().timestamp_millis())?;
                Ok(send)
            })
            .await
            .map_err(|_| dispatch::unavailable())
        },
        async || partition::flush(state, env).await,
    )
    .await?;
    Response::from_json(&send)
}

impl edaya_application::delivery::DeliveryProvider for dispatch::Provider<'_> {
    type Error = worker::Error;
    async fn send(&self, send: &Send) -> Acknowledgment {
        providers::deliver(self.0, send)
            .await
            .unwrap_or_else(providers::failure)
    }
    async fn finish(
        &self,
        delivery_id: String,
        attempt_id: String,
        outcome: Acknowledgment,
    ) -> Result<()> {
        dispatch::call(
            self.0,
            self.1,
            dispatch::FINISH,
            Receipt {
                delivery_id,
                attempt_id,
                outcome,
            },
        )
        .await?;
        Ok(())
    }
}
pub(super) async fn deliver(
    env: &Env,
    school: &SchoolId,
    send: Option<Send>,
) -> Result<&'static str> {
    edaya_application::delivery::deliver(&dispatch::Provider(env, Some(school)), send).await
}
pub(super) fn methods(env: &Env) -> domain::communications::DeliveryMethods {
    let mut configured: domain::communications::DeliveryMethods = var(env, "EDAYA_PHONE_METHODS")
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    if !providers::whatsapp_available(env) {
        use domain::communications::Method;
        configured.business.retain(|m| *m != Method::Whatsapp);
        configured.invitation.retain(|m| *m != Method::Whatsapp);
    }
    edaya_application::delivery::methods(configured, providers::available(env))
}
pub(super) fn has_adapter(env: &Env, req: &SchoolRequest) -> bool {
    req.method == "POST"
        && match req.path.as_str() {
            "/core/queries/get-school-notification-configuration" => true,
            "/core/queries/get-notification-template-preview" => {
                edaya_application::delivery::external_preview(
                    &req.body["channel"],
                    &req.body["event"],
                )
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
    use super::remote::{Failure, checked, respond};
    use edaya_application::delivery::{self as flow, Inspection};
    let operation = if query {
        Inspection::Preview
    } else {
        Inspection::Configuration
    };
    match flow::inspect(
        operation,
        async || {
            let res = internal(stub, serde_json::to_string(&req)?).await?;
            Ok::<_, Failure>(checked(res)?.json().await?)
        },
        |context| Ok(providers::preview(env, context)?),
    )
    .await
    {
        Ok(mut value) => {
            if !query {
                value["availability"]["whatsappVariants"] =
                    Value::Array(whatsapp::availability(env).await?);
            }
            reply(Ok(value))
        }
        Err(e) => respond(Err(e)),
    }
}
