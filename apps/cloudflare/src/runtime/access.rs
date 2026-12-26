//! Register caches where the source snapshot is read. Expired leases are
//! closed. A stale or failed invalidation cannot authorize a source commit.
use super::*;
use edaya_sqlite::partition::{Lease, Partition, Ticket};
use partition::Command;
use serde_json::json;

pub(super) async fn guarded(
    state: &State,
    env: &Env,
    operation: impl Fn(Driver) -> domain::Result<Value> + 'static,
) -> Result<Response> {
    before_commit(state, env, None, operation).await
}

pub(super) async fn before_commit(
    state: &State,
    env: &Env,
    drain: Option<Key>,
    operation: impl Fn(Driver) -> domain::Result<Value> + 'static,
) -> Result<Response> {
    reply(commit(state, env, drain, operation).await?)
}

/// Keep domain outcomes typed until the use case has handled rollback.
pub(super) async fn commit<T: 'static>(
    state: &State,
    env: &Env,
    drain: Option<Key>,
    operation: impl Fn(Driver) -> domain::Result<T> + 'static,
) -> Result<domain::Result<T>> {
    let Some(key) = partition::key(state) else {
        return Ok(Err(Error::Forbidden));
    };
    let operation = Rc::new(operation);
    // The domain handler is pure SQL. It may be run again after rollback,
    // including its authorization and existing idempotency checks.
    // Limit rounds of concurrent renewals, not the number of readers.
    // Drain one bounded page at a time and always retry the SQL after the
    // last acknowledgement. No source mutation survives a failed drain.
    let mut watermark = 0;
    let mut rounds = 0;
    loop {
        let dirty = Rc::new(RefCell::new(None));
        let changed = dirty.clone();
        let op = operation.clone();
        let source = key.clone();
        let guard = Driver(state.storage().sql());
        let result = edaya_sqlite_do::transaction(state, move |db| {
            let value = op(db)?;
            let repo = Partition::open(&guard, &source)?;
            let tickets = repo.changes(now().timestamp_millis())?;
            let Some(last) = tickets.last() else {
                return Ok(value);
            };
            let end = if last.token > watermark {
                repo.subscription_watermark()?
            } else {
                watermark
            };
            *changed.borrow_mut() = Some((tickets, end));
            Err(Error::Storage)
        })
        .await;
        let Some((tokens, end)) = dirty.take() else {
            return Ok(result);
        };
        if end > watermark {
            rounds += 1;
            if rounds > 8 {
                worker::console_error!("Lease renewal contention during source commit");
                return Ok(Err(Error::Storage));
            }
            watermark = end;
        }
        let drain = drain.as_ref();
        let mut replies = futures_util::stream::iter(tokens)
            .map(|t| async move {
                let command = if Some(&t.target) == drain {
                    Command::Drain(t.clone())
                } else {
                    Command::Invalidate(t.clone())
                };
                let response = partition::send(env, t.target.clone(), command).await?;
                if response.status_code() != 200 {
                    return Err(dispatch::unavailable());
                }
                Ok(t)
            })
            .buffered(4);
        while let Some(response) = replies.next().await {
            let ticket = response?;
            let db = Driver(state.storage().sql());
            Partition::open(&db, &key)
                .and_then(|p| p.forget(&ticket))
                .map_err(|_| dispatch::unavailable())?;
        }
    }
}

pub(super) fn subscribe(
    db: &Driver,
    source: &Key,
    target: &Key,
    scope: &str,
    initial: bool,
    versions: &Value,
) -> domain::Result<Value> {
    let repo = Partition::open(db, source)?;
    let platform = edaya_sqlite::platform::PlatformStore::new(db);
    let (id, payload) = match (source, target, scope) {
        (Key::School(_), _, "school") => {
            return Ok(json!(repo.subscribe_school(
                target,
                initial,
                versions,
                now().timestamp_millis()
            )?));
        }
        (Key::Platform, Key::Account(subject), "memberships") => {
            use edaya_platform::ports::tenants::Directory;
            let id = domain::SubjectId::new(subject)?;
            (subject.as_str(), json!(platform.candidates(&id)?))
        }
        (Key::Platform, target, "policy") if target.school().is_some() => {
            let school = target.school().ok_or(Error::Forbidden)?;
            let id = SchoolId::new(school)?;
            let p = edaya_platform::services::policies::published_policy(&platform, &id)?;
            (school, json!(p))
        }
        _ => return Err(Error::Forbidden),
    };
    let ticket = repo.subscribe(target, scope, id, now().timestamp_millis())?;
    Ok(json!(Lease { ticket, payload }))
}

pub(super) async fn get(state: &State, env: &Env, source: Key, scope: &str) -> Result<Lease> {
    get_or_primary(state, env, source, scope)
        .await?
        .ok_or_else(dispatch::unavailable)
}

/// Only an analytics reader can receive a redirect. A redirect confers no
/// access rights. The primary must authorize the original request itself.
pub(super) async fn get_or_primary(
    state: &State,
    env: &Env,
    source: Key,
    scope: &str,
) -> Result<Option<Lease>> {
    let target = partition::key(state).ok_or_else(dispatch::unavailable)?;
    let db = Driver(state.storage().sql());
    let repo = Partition::open(&db, &target).map_err(|_| dispatch::unavailable())?;
    if let Some(lease) = repo
        .lease(&source, scope, now().timestamp_millis())
        .map_err(|_| dispatch::unavailable())?
    {
        return Ok(Some(lease));
    }
    // Invalidation can overtake a subscribe response. Only retry that
    // specific race. Never reuse the rejected snapshot or retry a write.
    for _ in 0..3 {
        // A notification claim and a school change can race the alarm that
        // publishes the claim. Deliver local writes before requesting a new
        // snapshot. Never install an older version over pending changes.
        if scope == "school"
            && repo
                .pending_changes()
                .map_err(|_| dispatch::unavailable())?
        {
            partition::flush_pending_changes(state, env).await?;
            if repo
                .pending_changes()
                .map_err(|_| dispatch::unavailable())?
            {
                return Err(dispatch::unavailable());
            }
        }
        let mut response = partition::send(
            env,
            source.clone(),
            Command::Subscribe {
                versions: if scope == "school" {
                    repo.versions().map_err(|_| dispatch::unavailable())?
                } else {
                    Value::Null
                },
                initial: scope == "school"
                    && !repo.initialized().map_err(|_| dispatch::unavailable())?,
                target: target.clone(),
                scope: scope.into(),
            },
        )
        .await?;
        if response.status_code() != 200 {
            return Err(dispatch::unavailable());
        }
        let Some(lease) = response.json::<Option<Lease>>().await? else {
            return match (&source, &target, scope) {
                (Key::School(s), Key::SchoolAnalytics(t), "school") if s == t => Ok(None),
                _ => Err(dispatch::unavailable()),
            };
        };
        if lease.ticket.source != source
            || lease.ticket.scope != scope
            || lease.ticket.target != target
        {
            return Err(dispatch::unavailable());
        }
        let scope = scope.to_owned();
        let source = source.clone();
        let target = target.clone();
        let installed = edaya_sqlite_do::transaction(state, move |db| {
            let repo = Partition::open(&db, &target)?;
            let now = now().timestamp_millis();
            // A concurrent cold request may already have installed this scope.
            // Keep its valid ticket so neither request replaces the other's
            // snapshot or fails a later in-transaction access check. The source
            // invalidates all tokens up to and including its newest subscription.
            if let Some(current) = repo.lease(&source, &scope, now)? {
                return Ok(Some(current));
            }
            let mut lease = lease;
            let snapshot = if scope == "school" {
                Some(std::mem::replace(&mut lease.payload, json!(true)))
            } else {
                None
            };
            if repo.install(&lease, now)? {
                if let Some(data) = snapshot {
                    repo.install_school(&data)?;
                }
                if let Key::Account(id) = &target
                    && scope == "memberships"
                {
                    db.execute("DELETE FROM membership_index WHERE subject=?", &[id])?;
                    db.execute(
                        "INSERT INTO membership_index(subject,school) SELECT ?,value FROM json_each(?)",
                        &[id, &lease.payload.to_string()],
                    )?;
                }
                Ok(Some(lease))
            } else {
                Ok(None)
            }
        })
        .await
        .map_err(|_| dispatch::unavailable())?;
        if let Some(current) = installed {
            return Ok(Some(current));
        }
    }
    worker::console_error!("Lease invalidated during three consecutive refreshes");
    Err(dispatch::unavailable())
}

pub(super) fn check(db: &Driver, ticket: &Ticket) -> domain::Result<()> {
    Partition::open(db, &ticket.target)?.check(ticket, now().timestamp_millis())
}
