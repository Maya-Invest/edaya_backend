//! Persist before sending. Only the claim that delivered an event may acknowledge it.
use super::*;
use edaya_sqlite::partition::{DeliveryScope, NextDelivery};
use futures_util::future::{Either, select};

impl Recipient {
    pub(super) async fn emit(
        self,
        state: &State,
        env: &Env,
        write: impl FnOnce(&Driver, Partition<'_, Driver>) -> domain::Result<Value> + 'static,
    ) -> Result<Response> {
        wake_before(state, 1000).await?;
        let result = self.transaction(state, write).await;
        if result.is_ok() && !paused(env, "PAUSE_JOBS") {
            flush(state, env).await?;
        }
        reply(result)
    }
}

pub(in crate::runtime) async fn flush(state: &State, env: &Env) -> Result<()> {
    flush_target(state, env, DeliveryScope::Any, "background")
        .await
        .map(|_| ())
}

pub(in crate::runtime) async fn flush_correlation(
    state: &State,
    env: &Env,
    id: &str,
    operation: &'static str,
) -> Result<bool> {
    flush_target(state, env, DeliveryScope::Correlation(id.into()), operation)
        .await
        .inspect_err(|_| failure(operation, "storage"))
}

pub(in crate::runtime) async fn flush_pending_changes(state: &State, env: &Env) -> Result<()> {
    flush_target(state, env, DeliveryScope::Changes, "snapshot")
        .await
        .map(|_| ())
}

// Only fixed labels cross the logging boundary. Never format the peer response,
// a request, a correlation, a storage error or a Durable Object key.
pub(in crate::runtime) fn failure(operation: &'static str, stage: &'static str) {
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
