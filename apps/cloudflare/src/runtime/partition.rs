//! Internal owner protocol. This URL is only reachable by a namespace binding.
use super::*;
use edaya_sqlite::partition::{DECISIONS, Event, Outcome, Owner, Partition, ROWS, VERSION};
mod incoming;
mod leases;
mod operations;
mod outgoing;
pub(super) use outgoing::{failure, flush, flush_correlation, flush_pending_changes};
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
        request: Box<SchoolRequest>,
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
    match input.validate(state, owner) {
        Ok(work) => work.run(state, env).await,
        Err(error) => reply(Err(error)),
    }
}

// Never open storage, acquire a lease, schedule recovery or contact a peer
// using an unchecked envelope (including any nested delivery addresses).
struct Recipient(Key);

struct Validated {
    recipient: Recipient,
    command: Command,
}

// A reader can only be invalidated by the owner that may issue that lease.
fn subscription(source: &Key, reader: &Key, scope: &str) -> bool {
    source.check_peer(reader).is_ok()
        && match (source, scope) {
            (Key::School(_), "school") | (Key::Platform, "policy") => reader.school().is_some(),
            (Key::Platform, "memberships") => matches!(reader, Key::Account(_)),
            _ => false,
        }
}

impl Envelope {
    fn validate(self, state: &State, owner: Owner) -> domain::Result<Validated> {
        let target = &self.target;
        if self.version != VERSION || target.owner() != owner || key(state).as_ref() != Some(target)
        {
            return Err(Error::Forbidden);
        }
        let permitted = match &self.request {
            Command::Invalidate(ticket) | Command::Drain(ticket) => {
                &ticket.target == target
                    && ticket.token > 0
                    && subscription(&ticket.source, target, &ticket.scope)
            }
            Command::Subscribe {
                target: reader,
                scope,
                ..
            } => subscription(target, reader, scope),
            Command::Receive(event) => {
                target.check_peer(&event.source)?;
                event.version == VERSION
                    && &event.destination == target
                    && match event.stream.as_str() {
                        ROWS => {
                            owner == Owner::School
                                && matches!(
                                    event.source,
                                    Key::SchoolYear(..)
                                        | Key::SchoolFinance(_)
                                        | Key::SchoolNotifications(_)
                                        | Key::Conversation(..)
                                )
                        }
                        DECISIONS => {
                            matches!(owner, Owner::Account | Owner::Identifier)
                                && matches!(event.source, Key::Account(_) | Key::Identifier(..))
                        }
                        _ => true,
                    }
            }
            Command::Publish {
                destination,
                stream,
                id,
                ..
            } => {
                target.check_peer(destination)?;
                !stream.starts_with('_') && !id.starts_with("txn/")
            }
            Command::View { source, .. } => target.check_peer(source).is_ok(),
            Command::Candidates | Command::Messaging(_) | Command::Preferences(_) => {
                owner == Owner::Account
            }
            Command::Identity(_) => matches!(owner, Owner::Account | Owner::Identifier),
            Command::WakeBilling => owner == Owner::SchoolFinance,
            Command::Quota(_) => {
                matches!(target, Key::DeliveryLimiter(_, scope) if scope == "primary")
            }
            Command::Whatsapp(_) => {
                matches!(target, Key::DeliveryLimiter(provider, scope) if provider == "whatsapp" && scope == "primary")
            }
            Command::WhatsappReceipt(receipt) => {
                matches!(target, Key::SchoolNotifications(id) if id == receipt.school.as_str())
            }
            Command::Prime(_) | Command::CommitTimetable(_) => owner == Owner::SchoolYear,
            Command::Manifest => matches!(owner, Owner::School | Owner::SchoolYear),
            Command::Resolve(_) | Command::ReserveSchedule { .. } => owner == Owner::School,
            Command::Execute(_) => matches!(
                owner,
                Owner::SchoolYear
                    | Owner::SchoolFinance
                    | Owner::SchoolAnalytics
                    | Owner::SchoolNotifications
                    | Owner::Conversation
            ),
            Command::AuthorizeThread { .. } => owner == Owner::SchoolNotifications,
            Command::FinishThread(ticket) => {
                target.check_peer(&ticket.target)?;
                owner == Owner::SchoolNotifications
                    && &ticket.source == target
                    && matches!(ticket.target, Key::Conversation(..))
            }
            Command::Fence { .. } | Command::Release { .. } | Command::Check { .. } => true,
        };
        if !permitted {
            return Err(Error::Forbidden);
        }
        Ok(Validated {
            recipient: Recipient(self.target),
            command: self.request,
        })
    }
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
