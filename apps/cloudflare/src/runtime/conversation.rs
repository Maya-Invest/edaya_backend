//! A pending permission spans exactly one private round trip. The inbox
//! invalidates its upstream lease before waiting for older calls to finish.
//! Release before publishing rows, since publication itself changes the inbox.
use super::*;
use edaya_http::AuthorizedThread;
use edaya_sqlite::partition::{Partition, Ticket, thread_receipt};
use partition::Command;
use serde::Serialize;

#[derive(Serialize, Deserialize)]
struct Approval {
    ticket: Ticket,
    binding: String,
    action: AuthorizedThread,
    snapshot: Option<Value>,
}

pub(super) async fn authorize(
    state: &State,
    env: &Env,
    owner: Key,
    mut req: SchoolRequest,
    recover: bool,
) -> Result<Response> {
    let Some(target @ Key::Conversation(..)) = annual::direct(&req) else {
        return reply(Err(Error::Forbidden));
    };
    let school = req.school.as_str().to_owned();
    if owner != Key::SchoolNotifications(school.clone()) {
        return reply(Err(Error::Forbidden));
    }
    let binding = thread_receipt(&req).map_err(|_| dispatch::unavailable())?;
    let policy = access::get(state, env, Key::Platform, "policy").await?;
    req.policy = Some(serde_json::from_value(policy.payload)?);
    let reference = access::get(state, env, Key::School(school), "school").await?;
    let result = edaya_sqlite_do::transaction(state, move |db| {
        let Key::Conversation(_, id) = &target else {
            return Err(Error::Forbidden);
        };
        let inbox = Partition::open(&db, &owner)?;
        let at = now();
        let ticket = inbox.begin_thread(
            &target,
            &binding,
            &policy.ticket,
            &reference.ticket,
            at.timestamp_millis(),
        )?;
        let store = Store::open(&db, &req.school)?;
        let action = AuthorizedThread::prepare(&store, req, id, at)?;
        let snapshot = recover
            .then(|| inbox.school_snapshot(&target, true))
            .transpose()?;
        serde_json::to_value(Approval {
            ticket,
            binding,
            action,
            snapshot,
        })
        .map_err(|_| Error::Storage)
    })
    .await;
    reply(result)
}

fn empty(db: &Driver) -> domain::Result<bool> {
    Ok(db
        .documents("SELECT id AS doc FROM conversations LIMIT 1", &[])?
        .is_empty())
}

pub(super) async fn execute(
    state: &State,
    env: &Env,
    target: Key,
    req: SchoolRequest,
) -> Result<Response> {
    let owner = Key::SchoolNotifications(req.school.as_str().into());
    let write = !req.operation().query;
    if write {
        wake_before(state, 1000).await?;
    }
    let binding = thread_receipt(&req).map_err(|_| dispatch::unavailable())?;
    let recover = empty(&Driver(state.storage().sql())).map_err(|_| dispatch::unavailable())?;
    let mut response = partition::send(
        env,
        owner.clone(),
        Command::AuthorizeThread {
            request: serde_json::to_value(req)?,
            recover,
        },
    )
    .await?;
    if response.status_code() != 200 {
        return Ok(response);
    }
    let approval: Approval = response.json().await?;
    let ticket = approval.ticket;
    if ticket.target != target
        || ticket.source != owner
        || ticket.token <= 0
        || approval.binding != binding
    {
        return reply(Err(Error::Forbidden));
    }
    let until = ticket.until;
    let result = edaya_sqlite_do::transaction(state, move |db| {
        if until <= now().timestamp_millis() + 10_000 {
            return Err(Error::Forbidden);
        }
        let repo = Partition::open(&db, &target)?;
        if let Some(snapshot) = approval.snapshot
            && empty(&db)?
        {
            repo.install_school(&snapshot)?;
        }
        if write {
            repo.start_changes()?;
        }
        let value = approval.action.execute(&Store::for_thread(&db, &target)?)?;
        let event = if write {
            match repo.publish_changes(now().timestamp_millis())? {
                Some(id) => Some(id),
                None => repo.latest_pending_change()?,
            }
        } else {
            None
        };
        if until <= now().timestamp_millis() + 10_000 {
            return Err(Error::Forbidden);
        }
        Ok((value, event))
    })
    .await;
    let finished = partition::send(env, owner, Command::FinishThread(ticket)).await?;
    if finished.status_code() != 200 {
        return reply(Err(Error::Storage));
    }
    if let Ok((_, Some(ref event))) = result
        && !annual::published(state, env, event).await?
    {
        return reply(Err(Error::Storage));
    }
    reply(result.map(|(value, _)| value))
}

pub(super) async fn invalidate(state: &State, ticket: Ticket, drain: bool) -> Result<Response> {
    let key = ticket.target.clone();
    let result = edaya_sqlite_do::transaction(state, move |db| {
        let inbox = Partition::open(&db, &ticket.target)?;
        if drain && inbox.pending_changes()? {
            return Err(Error::Storage);
        }
        inbox.invalidate(&ticket)?;
        inbox.subscription_watermark()
    })
    .await;
    let watermark = match result {
        Ok(w) => w,
        Err(e) => return reply(Err(e)),
    };
    let db = Driver(state.storage().sql());
    let inbox = Partition::open(&db, &key).map_err(|_| dispatch::unavailable())?;
    let mut delay = 5;
    while watermark > 0
        && inbox
            .threads_pending(watermark, now().timestamp_millis())
            .map_err(|_| dispatch::unavailable())?
    {
        worker::Delay::from(std::time::Duration::from_millis(delay)).await;
        delay = (delay * 2).min(250);
    }
    reply(Ok(Value::Null))
}
