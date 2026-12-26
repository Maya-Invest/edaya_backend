//! Internal owner protocol. This URL is only reachable by a namespace binding.
use super::*;
use edaya_sqlite::partition::{
    DECISIONS, DeliveryScope, Event, NextDelivery, Outcome, Owner, Partition, VERSION,
};
use futures_util::future::{Either, select};
use serde::Serialize;
use serde_json::json;

pub(super) const PATH: &str = "/partition";
pub(super) fn key(state: &State) -> Option<Key> {
    Key::parse(&state.id().name()?).ok()
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    version: u8,
    target: Key,
    request: Command,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum Command {
    Invalidate(edaya_sqlite::partition::Ticket),
    Drain(edaya_sqlite::partition::Ticket),
    Subscribe {
        initial: bool,
        versions: Value,
        target: Key,
        scope: String,
    },
    Candidates,
    Messaging(Value),
    Preferences(Value),
    WakeBilling,
    Quota(String),
    Whatsapp(edaya_sqlite::partition::whatsapp::Command),
    WhatsappReceipt(edaya_sqlite::partition::whatsapp::Confirmation),
    Prime(onboarding::YearManifest),
    Manifest,
    Resolve(annual::Selector),
    Execute(Value),
    AuthorizeThread {
        request: Value,
        recover: bool,
    },
    FinishThread(edaya_sqlite::partition::Ticket),
    CommitTimetable(Value),
    ReserveSchedule {
        year: String,
        request: Value,
        commit: Option<timetable::Saved>,
    },
    Identity(identity::owner::Action),
    Receive(Event),
    Publish {
        destination: Key,
        stream: String,
        id: String,
        correlation: String,
        payload: Value,
    },
    View {
        source: Key,
        stream: String,
        resource: String,
    },
    Fence {
        scope: String,
        epoch: i64,
        operation: String,
    },
    Release {
        scope: String,
        epoch: i64,
        operation: String,
    },
    Check {
        scope: String,
        epoch: i64,
    },
}

pub(super) async fn send(env: &Env, target: Key, request: Command) -> Result<Response> {
    target.validate().map_err(|_| dispatch::unavailable())?;
    let stub = env
        .durable_object(target.owner().binding())?
        .get_by_name(&target.name())?;
    internal_at(
        stub,
        PATH,
        serde_json::to_string(&Envelope {
            version: VERSION,
            target,
            request,
        })?,
    )
    .await
}

pub(super) fn init(state: &State, owner: Owner) -> bool {
    if key(state).is_none_or(|key| key.owner() != owner) {
        return false;
    }
    schema(&Driver(state.storage().sql()), owner.schema()).is_ok()
}

// Split generated bootstrap scripts only at top-level CREATE boundaries.
// Trigger bodies contain semicolons and must remain a single SQLite statement.
pub(super) fn schema(db: &Driver, mut ddl: &str) -> domain::Result<()> {
    const LIMIT: usize = 64 * 1024;
    while ddl.len() > LIMIT {
        let at = ddl[..ddl.floor_char_boundary(LIMIT)]
            .rfind("\nCREATE ")
            .ok_or(Error::Storage)?
            + 1;
        db.execute(&ddl[..at], &[])?;
        ddl = &ddl[at..];
    }
    db.execute(ddl, &[])
}

pub(super) async fn fetch(
    state: &State,
    env: &Env,
    owner: Owner,
    mut req: Request,
) -> Result<Response> {
    if req.method() != Method::Post || req.url()?.as_str() != "https://edaya.internal/partition" {
        return reply(Err(Error::Missing));
    }
    let Ok(input) = req.json::<Envelope>().await else {
        return reply(Err(Error::Invalid("Invalid private request")));
    };
    if input.version != VERSION
        || input.target.owner() != owner
        || key(state).as_ref() != Some(&input.target)
    {
        return reply(Err(Error::Forbidden));
    }
    if matches!(input.request, Command::WakeBilling) {
        if owner != Owner::SchoolFinance {
            return reply(Err(Error::Forbidden));
        }
        wake_before(state, 1).await?;
        return Response::empty();
    }
    if let Command::Identity(action) = input.request {
        return identity::owner::run(state, env, input.target, action).await;
    }
    if let Command::Prime(plan) = input.request {
        return onboarding::install(state, env, input.target, plan).await;
    }
    if let Command::AuthorizeThread { request, recover } = input.request {
        return conversation::authorize(
            state,
            env,
            input.target,
            serde_json::from_value(request)?,
            recover,
        )
        .await;
    }
    if owner == Owner::SchoolNotifications
        && let Command::Invalidate(ref ticket) | Command::Drain(ref ticket) = input.request
    {
        return conversation::invalidate(
            state,
            ticket.clone(),
            matches!(input.request, Command::Drain(_)),
        )
        .await;
    }
    if let Command::Execute(raw) = input.request {
        return annual::execute(state, env, input.target, serde_json::from_value(raw)?, None).await;
    }
    if let Command::ReserveSchedule {
        year,
        request,
        commit,
    } = input.request
    {
        return timetable::reserve(state, env, input.target, year, request, commit).await;
    }
    if let Command::CommitTimetable(raw) = input.request {
        let batch: timetable::Commit = serde_json::from_value(raw)?;
        return annual::execute(
            state,
            env,
            input.target,
            batch.request,
            Some((batch.revision, batch.sessions)),
        )
        .await;
    }
    if let Command::Receive(ref event) = input.request
        && event.stream == edaya_sqlite::partition::ROWS
    {
        let event = event.clone();
        let key = input.target;
        let Some(id) = key.school() else {
            return reply(Err(Error::Forbidden));
        };
        let school = SchoolId::new(id).map_err(|_| dispatch::unavailable())?;
        wake_before(state, 1000).await?;
        let response = access::guarded(state, env, move |db| {
            let repo = Partition::open(&db, &key)?;
            let outcome = repo.project_changes(&event)?;
            if outcome == Outcome::Applied && matches!(event.source, Key::Conversation(..)) {
                for resource in repo.projected_notes(&event)? {
                    let id = SchoolId::new(key.school().ok_or(Error::Forbidden)?)?;
                    edaya_school::services::notifications::conversation_notice(
                        &Store::open(&db, &id)?,
                        now(),
                        &resource,
                    )?;
                }
            }
            Ok(json!(outcome))
        })
        .await?;
        if response.status_code() == 200
            && providers::available(env)
            && !matches!(input.request,Command::Receive(ref e) if matches!(e.source,Key::SchoolNotifications(_)))
        {
            dispatch::after_commit(env, state, Some(&school)).await;
        }
        return Ok(response);
    }
    if matches!(&input.request, Command::Candidates) {
        let Key::Account(subject) = &input.target else {
            return reply(Err(Error::Forbidden));
        };
        let lease = access::get(state, env, Key::Platform, "memberships").await?;
        let db = Driver(state.storage().sql());
        access::check(&db, &lease.ticket).map_err(|_| dispatch::unavailable())?;
        use edaya_platform::ports::tenants::Directory;
        return reply(
            domain::SubjectId::new(subject)
                .and_then(|s| edaya_sqlite::platform::PlatformStore::new(db).candidates(&s))
                .map(|v| json!(v)),
        );
    }
    let bootstrap = env
        .secret("EDAYA_PLATFORM_BOOTSTRAP")
        .ok()
        .map(|s| s.to_string());
    #[cfg(feature = "local-fixtures")]
    let fixtures = env
        .var("EDAYA_PLATFORM_FIXTURES")
        .ok()
        .map(|s| s.to_string());
    #[cfg(feature = "local-fixtures")]
    let schools = env.var("EDAYA_FIXTURES").ok().map(|v| v.to_string());
    let settings = env.clone();
    let emit = matches!(
        &input.request,
        Command::Publish { .. } | Command::WhatsappReceipt(_)
    );
    if matches!(&input.request,Command::Receive(e) if e.stream==DECISIONS) {
        wake_before(state, 1000).await?;
    }
    if emit {
        wake_before(state, 1000).await?;
    }
    let result = edaya_sqlite_do::transaction(state, move |db| {
        let repo = Partition::open(&db, &input.target)?;
        match input.request {
            Command::WhatsappReceipt(receipt) => {
                if input.target != Key::SchoolNotifications(receipt.school.as_str().to_owned()) {
                    return Err(Error::Forbidden);
                }
                repo.start_changes()?;
                let changed = edaya_school::services::notifications::dispatch::whatsapp_receipt(
                    &Store::open(&db, &receipt.school)?,
                    &receipt.school,
                    &receipt.delivery,
                    &receipt.attempt,
                    domain::notifications::delivery::Receipt {
                        status: receipt.status,
                        destination: None,
                        provider_message_id: receipt.id,
                        occurred_at: Instant::from_timestamp(receipt.timestamp, 0)
                            .ok_or(Error::Storage)?,
                    },
                )?;
                repo.publish_changes(now().timestamp_millis())?;
                Ok(json!(changed))
            }
            Command::Whatsapp(command) => repo.whatsapp(command, now().timestamp()),
            Command::Quota(attempt) => {
                let Key::DeliveryLimiter(method, scope) = &input.target else {
                    return Err(Error::Forbidden);
                };
                let (name, default) = match method.as_str() {
                    "email" => ("EDAYA_EMAIL_PER_SECOND", 10),
                    "whatsapp" => ("EDAYA_WHATSAPP_PER_SECOND", 10),
                    "push" => ("EDAYA_PUSH_PER_SECOND", 50),
                    _ => return Err(Error::Forbidden),
                };
                if scope != "primary" {
                    return Err(Error::Forbidden);
                }
                let rate = var(&settings, name)
                    .ok()
                    .and_then(|r| r.parse::<u32>().ok())
                    .unwrap_or(default);
                Ok(json!(repo.slot(
                    &attempt,
                    now().timestamp_millis(),
                    rate
                )?))
            }
            Command::Manifest => Ok(json!(onboarding::manifest(&db, &input.target)?)),
            Command::Prime(_)
            | Command::WakeBilling
            | Command::Candidates
            | Command::Identity(_)
            | Command::AuthorizeThread { .. }
            | Command::Execute(_)
            | Command::ReserveSchedule { .. }
            | Command::CommitTimetable(_) => Err(Error::Forbidden),
            Command::FinishThread(ticket) => {
                if owner != Owner::SchoolNotifications
                    || !matches!(ticket.target, Key::Conversation(..))
                {
                    return Err(Error::Forbidden);
                }
                repo.forget(&ticket)?;
                Ok(Value::Null)
            }
            Command::Messaging(raw) => {
                let operation: domain::notifications::messaging::Operation =
                    serde_json::from_value(raw).map_err(|_| Error::Storage)?;
                let subject = operation.account.subject_id.clone();
                if input.target != Key::Account(subject.as_str().into()) {
                    return Err(Error::Forbidden);
                }
                let account = edaya_sqlite::platform::PlatformStore::new(&db);
                let result = edaya_school::services::notifications::messaging::run(
                    account.messaging(),
                    &subject,
                    operation,
                    now(),
                )?;
                serde_json::to_value(result).map_err(|_| Error::Storage)
            }
            Command::Preferences(raw) => {
                use edaya_school::ports::notifications::Messaging;
                let account: domain::notifications::messaging::Account =
                    serde_json::from_value(raw).map_err(|_| Error::Storage)?;
                if input.target != Key::Account(account.subject_id.as_str().into()) {
                    return Err(Error::Forbidden);
                }
                Ok(json!(
                    edaya_sqlite::platform::PlatformStore::new(&db).preferences(&account)?
                ))
            }
            Command::Resolve(selector) => {
                let Key::School(id) = &input.target else {
                    return Err(Error::Forbidden);
                };
                let id = SchoolId::new(id)?;
                #[cfg(feature = "local-fixtures")]
                school::initialize_fixture(&db, &id, schools)?;
                Store::open(&db, &id)?;
                Ok(json!(
                    selector
                        .resolve(&db)?
                        .or(annual::Selector::Default.resolve(&db)?)
                ))
            }
            Command::Invalidate(ticket) => {
                repo.invalidate(&ticket)?;
                Ok(Value::Null)
            }
            Command::Drain(ticket) => {
                if repo.pending_changes()? {
                    return Err(Error::Storage);
                }
                repo.invalidate(&ticket)?;
                Ok(Value::Null)
            }
            Command::Subscribe {
                target,
                scope,
                initial,
                versions,
            } => {
                #[cfg(feature = "local-fixtures")]
                if let Key::School(id) = &input.target {
                    school::initialize_fixture(&db, &SchoolId::new(id)?, schools)?;
                }
                if input.target == Key::Platform {
                    #[cfg(feature = "local-fixtures")]
                    if let Some(raw) = fixtures
                        && db
                            .documents("SELECT doc FROM system_settings", &[])?
                            .is_empty()
                    {
                        let seed: edaya_sqlite::platform::InitialPlatform =
                            serde_json::from_str(&raw).map_err(|_| Error::Storage)?;
                        seed.initialize(&db)?;
                    }
                    edaya_sqlite::platform::bootstrap(&db, bootstrap.as_deref(), now())?;
                }
                access::subscribe(&db, &input.target, &target, &scope, initial, &versions)
            }
            Command::Receive(event) if event.stream == DECISIONS => {
                if !matches!(owner, Owner::Account | Owner::Identifier) {
                    return Err(Error::Forbidden);
                }
                Ok(json!(
                    repo.deliver_decision(&event, identity::owner::apply)?
                ))
            }
            Command::Receive(event) => Ok(json!(repo.receive(&event)?)),
            Command::Publish {
                destination,
                stream,
                id,
                correlation,
                payload,
            } => {
                if stream.starts_with('_') || id.starts_with("txn/") {
                    return Err(Error::Forbidden);
                }
                let event = repo.enqueue(
                    &destination,
                    &stream,
                    &id,
                    &correlation,
                    &payload,
                    now().timestamp_millis(),
                )?;
                Ok(json!({"serial":event.serial}))
            }
            Command::View {
                source,
                stream,
                resource,
            } => Ok(json!(repo.view(&source, &stream, &resource)?)),
            Command::Fence {
                scope,
                epoch,
                operation,
            } => {
                repo.fence(&scope, epoch, &operation)?;
                Ok(Value::Null)
            }
            Command::Release {
                scope,
                epoch,
                operation,
            } => {
                repo.release(&scope, epoch, &operation)?;
                Ok(Value::Null)
            }
            Command::Check { scope, epoch } => {
                repo.authorize(&scope, epoch)?;
                Ok(Value::Null)
            }
        }
    })
    .await;
    if emit && result.is_ok() && !paused(env, "PAUSE_JOBS") {
        flush(state, env).await?;
    }
    reply(result)
}

pub(super) async fn flush(state: &State, env: &Env) -> Result<()> {
    flush_target(state, env, DeliveryScope::Any, "background")
        .await
        .map(|_| ())
}

pub(super) async fn flush_correlation(
    state: &State,
    env: &Env,
    id: &str,
    operation: &'static str,
) -> Result<bool> {
    flush_target(state, env, DeliveryScope::Correlation(id.into()), operation)
        .await
        .inspect_err(|_| failure(operation, "storage"))
}

pub(super) async fn flush_pending_changes(state: &State, env: &Env) -> Result<()> {
    flush_target(state, env, DeliveryScope::Changes, "snapshot")
        .await
        .map(|_| ())
}

// Only fixed labels cross the logging boundary. Never format the peer response,
// a request, a correlation, a storage error or a Durable Object key.
pub(super) fn failure(operation: &'static str, stage: &'static str) {
    worker::console_warn!("outbox.failure operation={} stage={}", operation, stage);
}

async fn deliver_event(
    env: &Env,
    event: &Event,
    deadline: i64,
) -> std::result::Result<Outcome, &'static str> {
    let remaining = deadline - now().timestamp_millis();
    if remaining <= 0 {
        return Err("timeout");
    }
    let receive = async {
        let mut response = send(
            env,
            event.destination.clone(),
            Command::Receive(event.clone()),
        )
        .await
        .map_err(|_| "peer_unavailable")?;
        if response.status_code() != 200 {
            return Err("peer_refused");
        }
        response
            .json::<Outcome>()
            .await
            .map_err(|_| "invalid_reply")
    };
    let timeout = worker::Delay::from(std::time::Duration::from_millis(remaining as u64));
    match select(std::pin::pin!(receive), std::pin::pin!(timeout)).await {
        Either::Left((result, _)) => result,
        Either::Right(_) => Err("timeout"),
    }
}

async fn flush_target(
    state: &State,
    env: &Env,
    target: DeliveryScope,
    operation: &'static str,
) -> Result<bool> {
    let owner = key(state).ok_or_else(dispatch::unavailable)?;
    let background = matches!(target, DeliveryScope::Any);
    // Bound both productive work and observations of another attempt's lease.
    // Completion is still checked by the caller against durable storage.
    let mut claims = if background { 16 } else { 128 };
    let mut waits = 64;
    let deadline = now().timestamp_millis() + if background { 30_000 } else { 5_000 };
    let mut delay = 5_u64;
    let mut failure_stage = None;
    loop {
        let remaining = deadline - now().timestamp_millis();
        if remaining <= 0 || claims == 0 || waits == 0 {
            if !background {
                failure_stage.get_or_insert(if claims == 0 {
                    "claim_limit"
                } else {
                    "timeout"
                });
            }
            break;
        }
        let source = owner.clone();
        let scope = target.clone();
        let next = edaya_sqlite_do::transaction(state, move |db| {
            Partition::open(&db, &source)?.next_delivery(now().timestamp_millis(), &scope)
        })
        .await
        .map_err(|_| dispatch::unavailable())?;
        let delivery = match next {
            NextDelivery::Claimed(delivery) => delivery,
            NextDelivery::InFlight if !background => {
                waits -= 1;
                worker::Delay::from(std::time::Duration::from_millis(
                    delay.min(remaining as u64),
                ))
                .await;
                delay = (delay * 2).min(50);
                continue;
            }
            NextDelivery::Deferred if !background => {
                failure_stage.get_or_insert("deferred");
                break;
            }
            _ => break,
        };
        claims -= 1;
        delay = 5;
        // Only the persisted event is retried, with the same receipt key.
        // A late response cannot acknowledge a different delivery claim.
        wake_before(state, 30_000).await?;
        let outcome = deliver_event(env, &delivery.event, deadline).await;
        if let Err(stage) = outcome {
            failure_stage.get_or_insert(stage);
        }
        let source = owner.clone();
        edaya_sqlite_do::transaction(state, move |db| {
            let repo = Partition::open(&db, &source)?;
            let at = now().timestamp_millis();
            match outcome {
                Ok(Outcome::Applied | Outcome::Duplicate | Outcome::Stale) => {
                    repo.acknowledge(&delivery, at)
                }
                Ok(Outcome::Gap(missing)) => repo.replay(&delivery, missing, at),
                Err(_) => repo.retry(&delivery, at),
            }
        })
        .await
        .map_err(|_| dispatch::unavailable())?;
    }
    let db = Driver(state.storage().sql());
    let repo = Partition::open(&db, &owner).map_err(|_| dispatch::unavailable())?;
    if let Some(deadline) = repo.deadline().map_err(|_| dispatch::unavailable())? {
        wake_before(state, (deadline - now().timestamp_millis()).max(1)).await?;
    }
    // Another execution can finish during alarm scheduling. Check the durable
    // result last, including when the time or work budget has been consumed.
    let complete = match target {
        DeliveryScope::Any => Ok(true),
        DeliveryScope::Changes => repo.pending_changes().map(|pending| !pending),
        DeliveryScope::Correlation(id) => repo.acknowledged(&id),
    }
    .map_err(|_| dispatch::unavailable())?;
    if !complete || (background && failure_stage.is_some()) {
        failure(operation, failure_stage.unwrap_or("unacknowledged"));
    }
    Ok(complete)
}

pub(super) async fn alarm(state: &State, env: &Env) -> Result<bool> {
    if paused(env, "PAUSE_SCHEDULER") || paused(env, "PAUSE_JOBS") {
        wake_before(state, 60_000).await?;
        return Ok(false);
    }
    if let Some(k @ (Key::Account(_) | Key::Identifier(..))) = key(state) {
        identity::owner::alarm(state, env, k).await?;
    }
    flush(state, env).await?;
    if let Some(Key::SchoolNotifications(name)) = key(state) {
        let school = SchoolId::new(&name).map_err(|_| dispatch::unavailable())?;
        let days = var(env, "EDAYA_DELIVERY_DETAIL_DAYS")
            .ok()
            .and_then(|v| v.parse::<u16>().ok());
        let outcome = edaya_application::jobs::notification_tick(
            days,
            async || dispatch::signal(env, state, Some(&school)).await,
            async |days| {
                let school = school.clone();
                edaya_sqlite_do::transaction(state, move |db| {
                    edaya_school::services::read_models::projections::expire_delivery_details(
                        &Store::open(db, &school)?,
                        now(),
                        days,
                    )
                })
                .await
                .map_err(|_| dispatch::unavailable())
            },
        )
        .await?;
        if let Some(delay) = outcome.delay_ms(now()) {
            wake_before(state, delay).await?;
        }
    }
    if let Some(owner @ (Key::SchoolYear(..) | Key::SchoolFinance(_))) = key(state) {
        jobs::advance(state, env, owner).await?;
    }
    Ok(true)
}

macro_rules! object {
    ($class:ident) => {
        #[durable_object]
        pub struct $class {
            state: State,
            env: Env,
            ready: bool,
        }
        impl DurableObject for $class {
            fn new(state: State, env: Env) -> Self {
                let ready = init(&state, Owner::$class);
                Self { state, env, ready }
            }
            async fn fetch(&self, req: Request) -> Result<Response> {
                if !self.ready {
                    return reply(Err(Error::Forbidden));
                }
                if Owner::$class == Owner::SchoolNotifications {
                    match req.path().as_str() {
                        dispatch::DEFER => return dispatch::defer(&self.state, req).await,
                        dispatch::QUARANTINE => {
                            return dispatch::quarantine(&self.state, req).await;
                        }
                        dispatch::RECOVER | dispatch::CLAIM | dispatch::FINISH => {
                            return notifications::handle(&self.state, &self.env, req).await;
                        }
                        _ => {}
                    }
                }
                fetch(&self.state, &self.env, Owner::$class, req).await
            }
            async fn alarm(&self) -> Result<Response> {
                alarm(&self.state, &self.env).await?;
                Response::empty()
            }
        }
    };
}
object!(Identifier);
object!(SchoolYear);
object!(SchoolFinance);
object!(SchoolNotifications);
object!(SchoolAnalytics);
object!(Conversation);
object!(DeliveryLimiter);
