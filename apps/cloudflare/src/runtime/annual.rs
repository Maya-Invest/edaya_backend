//! Annual routes keep the original request, including optional selectors.
//! A directory entry only chooses a database. The destination rechecks
//! ownership, live leases, login scope and the domain's original grants.
use super::*;
use crate::routes::{self, Lead};
use edaya_sqlite::partition::Partition;
pub(super) use edaya_sqlite::partition::Selector;
use partition::Command;
use std::collections::BTreeMap;

pub(super) fn accepts(method: &str, path: &str) -> bool {
    routes::resolve(method, path).is_some_and(|r| {
        matches!(
            r.owner,
            Lead::SchoolYear
                | Lead::SchoolFinance
                | Lead::SchoolNotifications
                | Lead::SchoolAnalytics
                | Lead::Conversation
        ) || r.family == "composed-read"
    })
}

pub(super) fn selector(req: &SchoolRequest) -> Selector {
    Selector::from_request(&req.path, &req.body, req.year.as_ref().map(|y| y.as_str()))
}
pub(super) fn direct(req: &SchoolRequest) -> Option<Key> {
    let school = req.school.as_str().to_owned();
    let route = routes::resolve(&req.method, &req.path)?;
    Some(match route.owner {
        Lead::SchoolFinance => Key::SchoolFinance(school),
        Lead::SchoolAnalytics => Key::SchoolAnalytics(school),
        Lead::Worker if route.family == "composed-read" => Key::SchoolAnalytics(school),
        Lead::Conversation => {
            if matches!(
                req.path.as_str(),
                "/core/commands/start-conversation" | "/core/commands/start-teacher-conversation"
            ) {
                let scope = (
                    &req.principal.subject,
                    &req.kind,
                    &req.actor,
                    &req.path,
                    req.body["requestId"].as_str().unwrap_or_default().trim(),
                );
                return Key::thread(&school, &scope).ok();
            }
            let id = req.body["conversationId"]
                .as_str()
                .unwrap_or_default()
                .trim();
            Key::Conversation(
                school,
                if edaya_sqlite::partition::valid(id) {
                    id.into()
                } else {
                    "invalid".into()
                },
            )
        }
        Lead::SchoolNotifications => Key::SchoolNotifications(school),
        _ => return None,
    })
}
type Directory = BTreeMap<(String, Selector), String>;
thread_local! {static CACHE: RefCell<Directory>=const { RefCell::new(Directory::new()) };}

async fn lookup(env: &Env, id: &str, selector: Selector) -> remote::Remote<Option<String>> {
    let command = Command::Resolve(selector);
    Ok(
        remote::checked(partition::send(env, Key::School(id.into()), command).await?)?
            .json()
            .await?,
    )
}

async fn resolve(env: &Env, key: &(String, Selector)) -> remote::Remote<String> {
    if let Some(year) = lookup(env, &key.0, key.1.clone()).await? {
        if key.1 != Selector::Default {
            CACHE.with(|c| {
                let mut c = c.borrow_mut();
                if c.len() >= 1024 {
                    c.clear()
                }
                c.insert(key.clone(), year.clone());
            });
        }
        return Ok(year);
    }
    // The default is a one-request fallback, never a directory entry.
    if key.1 != Selector::Default
        && let Some(year) = lookup(env, &key.0, Selector::Default).await?
    {
        return Ok(year);
    }
    Err(Error::Forbidden.into())
}

pub(super) async fn route(env: &Env, request: SchoolRequest) -> Result<Response> {
    let id = request.school.as_str().to_owned();
    if let Some(target) = direct(&request) {
        let analytics_read = matches!(target, Key::SchoolAnalytics(_)) && request.operation().query;
        let result = partition::send(
            env,
            target,
            Command::Execute(serde_json::to_value(&request)?),
        )
        .await;
        if !analytics_read {
            return result;
        }
        // A failed analytics dispatch can also race a snapshot refresh before
        // confirmation. Fall back once on transport failure or an explicit
        // redirect. Preserve every domain response, including access denials.
        match result {
            Ok(response) if response.status_code() != 421 => return Ok(response),
            Err(_) => worker::console_warn!("Analytics dispatch failed, reading from School"),
            Ok(_) => {}
        }
        // Internal redirect only. Reuse the original principal and selectors,
        // never a cached policy or grant from the analytics object.
        return internal(
            env.durable_object("SCHOOLS")?
                .get_by_name(&Key::School(id).name())?,
            serde_json::to_string(&request)?,
        )
        .await;
    }
    let key = (id.clone(), selector(&request));
    // A list without a year or an annual resource can span several years.
    // Preserve the domain's single ordering, filtering and page boundaries.
    if key.1 == Selector::Default && request.operation().query {
        return internal(
            env.durable_object("SCHOOLS")?
                .get_by_name(&Key::School(id).name())?,
            serde_json::to_string(&request)?,
        )
        .await;
    }
    let solve = edaya_http::timetable_generation::accepts(&request.method, &request.path);
    // A class may have moved. Resolve it before preparing a plan, since
    // redirecting after the solver runs could repeat a commit.
    let cached = CACHE
        .with(|c| c.borrow().get(&key).cloned())
        .filter(|year| {
            !matches!(key.1, Selector::Resource(..))
                || (!solve
                    && request.year.as_ref().is_none_or(|y| y.as_str() == year)
                    && body_matches(&request, &key.1, year))
        });
    let body = serde_json::to_value(&request)?;
    for attempt in 0..2 {
        let year = if let Some(y) = cached.as_ref().filter(|_| attempt == 0) {
            y.clone()
        } else {
            match resolve(env, &key).await {
                Ok(year) => year,
                Err(error) => return remote::respond(Err(error)),
            }
        };
        if request.year.as_ref().is_some_and(|y| y.as_str() != year) {
            return reply(Err(Error::Forbidden));
        }
        if !body_matches(&request, &key.1, &year) {
            // A missing year or a conflicting class needs the original domain
            // error under live authorization. Never send a misaddressed RPC.
            return internal(
                env.durable_object("SCHOOLS")?
                    .get_by_name(&Key::School(id).name())?,
                serde_json::to_string(&request)?,
            )
            .await;
        }
        let target = Key::SchoolYear(id.clone(), year);
        if solve {
            return timetable::generate(env, target, request).await;
        }
        let result = partition::send(env, target, Command::Execute(body.clone())).await?;
        if result.status_code() != 421 {
            return Ok(result);
        }
        CACHE.with(|c| c.borrow_mut().remove(&key));
    }
    reply(Err(Error::Forbidden))
}

fn body_matches(req: &SchoolRequest, key: &Selector, year: &str) -> bool {
    // A class (or the first class in a list) takes directory precedence,
    // but the timetable's own year must also match the destination.
    !matches!(key, Selector::Year(y) if y != year)
        && (!timetable::reserves(req)
            || req.body["academicYearId"]
                .as_str()
                .is_none_or(|y| y == year))
}

// Validate the request's own routing fields before contacting a source.
// Resource selectors still need a live, transaction-bound directory lookup.
pub(super) fn targets(req: &SchoolRequest, target: &Key) -> bool {
    target.school() == Some(req.school.as_str())
        && accepts(&req.method, &req.path)
        && match target {
            Key::SchoolYear(_, year) => {
                direct(req).is_none()
                    && req.year.as_ref().is_none_or(|y| y.as_str() == year)
                    && body_matches(req, &selector(req), year)
            }
            other => direct(req).as_ref() == Some(other),
        }
}

pub(super) async fn execute(
    state: &State,
    env: &Env,
    target: Key,
    mut req: SchoolRequest,
    commit: Option<timetable::Saved>,
) -> Result<Response> {
    let Some(school) = target.school() else {
        return reply(Err(Error::Forbidden));
    };
    let solve = edaya_http::timetable_generation::accepts(&req.method, &req.path);
    if !targets(&req, &target) || (commit.is_some() && !solve) {
        return reply(Err(Error::Forbidden));
    }
    if matches!(target, Key::Conversation(..)) {
        return conversation::execute(state, env, target, req).await;
    }
    let operation = match req.path.as_str() {
        "/core/commands/register-push-device" => "push_register",
        "/core/commands/mark-delivery-read" => "delivery_read",
        _ => "annual",
    };

    let policy = access::get(state, env, Key::Platform, "policy")
        .await
        .inspect_err(|_| partition::failure(operation, "policy"))?;
    req.policy = Some(
        serde_json::from_value(policy.payload)
            .inspect_err(|_| partition::failure(operation, "policy"))?,
    );
    let Some(reference) =
        access::get_or_primary(state, env, Key::School(school.to_owned()), "school")
            .await
            .inspect_err(|_| partition::failure(operation, "snapshot"))?
    else {
        return Ok(Response::empty()?.with_status(421));
    };
    let notifications = matches!(target, Key::SchoolNotifications(_));
    let school_id = req.school.clone();
    let at = now();
    // Only conflicting lesson times require a school-wide decision. A
    // single-year school already has the complete calendar in this object.
    if let Key::SchoolYear(_, year) = &target
        && timetable::reserves(&req)
        && !Driver(state.storage().sql())
            .documents(
                "SELECT id AS doc FROM years ORDER BY rowid LIMIT 1 OFFSET 1",
                &[],
            )
            .map_err(|_| dispatch::unavailable())?
            .is_empty()
    {
        return partition::send(
            env,
            Key::School(school.into()),
            Command::ReserveSchedule {
                year: year.clone(),
                request: Box::new(req),
                commit,
            },
        )
        .await;
    }
    let write = !matches!(target, Key::SchoolAnalytics(_))
        && !req.operation().query
        && (!solve || commit.is_some());
    if write {
        // Keep these lease checks and the retry lookup synchronous. A lease
        // can expire during scheduling, so the transaction must check again.
        if let Err(error) = req.preflight_billing_retry(at, || {
            let db = Driver(state.storage().sql());
            access::check(&db, &policy.ticket)?;
            access::check(&db, &reference.ticket)?;
            Store::open(db, &req.school)
        }) {
            return reply(Err(error));
        }
        wake_before(state, 1000)
            .await
            .inspect_err(|_| partition::failure(operation, "schedule"))?
    }
    let methods = notifications::methods(env);
    let guard = Driver(state.storage().sql());
    let result = edaya_sqlite_do::transaction(state, move |db| {
        access::check(&db, &policy.ticket)?;
        // The lease can be invalidated between lookup and this transaction.
        // Never use a revoked snapshot or replay a command.
        match access::check(&db, &reference.ticket) {
            Err(Error::Forbidden)
                if matches!(target, Key::SchoolAnalytics(_)) && req.operation().query =>
            {
                return Ok(None);
            }
            other => other?,
        }
        let key = selector(&req);
        if let Key::SchoolYear(_, year) = &target
            && key != Selector::Default
            && key.resolve(&db)?.is_some_and(|y| y != *year)
        {
            return Ok(None);
        }
        let repo = Store::open(db, &req.school)?;
        if write {
            Partition::open(&guard, &target)?.start_changes()?;
        }
        let result = if let Some((revision, sessions)) = commit {
            edaya_http::timetable_generation::commit(&repo, req, at, &revision, &sessions)?;
            Value::Null
        } else if solve {
            serde_json::to_value(edaya_http::timetable_generation::prepare(&repo, req, at)?)
                .map_err(|_| Error::Storage)?
        } else {
            edaya_http::with_delivery(&repo, req, at, None, methods)?
        };
        let event = if write {
            Partition::open(&guard, &target)?.publish_or_pending(at.timestamp_millis())?
        } else {
            None
        };
        Ok(Some((result, event)))
    })
    .await;
    if matches!(result, Err(Error::Storage)) && operation != "annual" {
        partition::failure(operation, "transaction");
    }
    if matches!(result, Ok(None)) {
        return Ok(Response::empty()?.with_status(421));
    }
    if let Ok(Some((_, Some(ref event)))) = result
        && !partition::flush_correlation(state, env, event, operation).await?
    {
        return reply(Err(Error::Storage));
    }
    if notifications && write && result.is_ok() {
        dispatch::after_commit(env, state, Some(&school_id)).await;
    }
    reply(result.and_then(|v| v.map(|(value, _)| value).ok_or(Error::Forbidden)))
}
