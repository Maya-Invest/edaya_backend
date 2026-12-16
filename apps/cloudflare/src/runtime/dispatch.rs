//! Only opaque tickets cross the queue. The owning object checks the ticket
//! against its current outbox and commits a claim before releasing any payload.
use super::*;
use edaya_platform::domain::onboarding::invitation::Work;
use edaya_sqlite::{dispatch::Invitation, platform::PlatformStore};
use worker::MessageExt;

pub(super) const DEFER: &str = "/notifications/defer";
pub(super) const CLAIM: &str = "/notifications/claim";
pub(super) const FINISH: &str = "/notifications/finish";
pub(super) const RECOVER: &str = "/notifications/recover";
pub(super) const QUARANTINE: &str = "/notifications/quarantine";
// One initial delivery and four retries, pinned by the release configuration.
const MAX_ATTEMPTS: u32 = 5;

#[derive(serde::Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Job {
    school: Option<SchoolId>,
    ticket: String,
}

#[derive(serde::Serialize, Deserialize)]
enum Mail {
    Profile(SchoolId, String),
    Administration(Work),
}

pub(super) fn unavailable() -> worker::Error {
    worker::Error::RustError("Dispatch unavailable".into())
}

fn paused(env: &Env) -> bool {
    env.var("PAUSE_JOBS").is_ok_and(|s| s.to_string() == "true")
}

async fn publish(env: &Env, state: &State, owner: Option<&SchoolId>) -> Result<()> {
    if !providers::available(env) {
        return Ok(());
    }
    if paused(env) {
        return wake_before(state, 60_000).await;
    }
    if let Some(id) = owner
        && matches!(partition::key(state), Some(Key::School(_)))
    {
        // Only the notification owner publishes and claims delivery tickets.
        call(env, Some(id), RECOVER, ()).await?;
        return Ok(());
    }
    let queue = env.queue("NOTIFICATION_JOBS")?;
    let school = owner.cloned();
    let batch = edaya_sqlite_do::transaction(state, move |db| {
        let at = now();
        match school {
            Some(id) => Store::open(db, &id)?.publish_deliveries(at),
            None => PlatformStore::new(db).publish_invitations(at),
        }
    })
    .await
    .map_err(|_| unavailable())?;
    if let Some(deadline) = batch.wake_ms {
        wake_before(state, (deadline - now().timestamp_millis()).max(1)).await?;
    }
    if batch.tickets.is_empty() {
        return Ok(());
    }
    let jobs = batch.tickets.iter().map(|ticket| Job {
        school: owner.cloned(),
        ticket: ticket.clone(),
    });
    if queue.send_batch::<Job, _>(jobs).await.is_err() {
        // Publication may have succeeded. Invalidate *only* these tickets so a late
        // notification cannot claim a replacement or an already-reserved attempt.
        edaya_sqlite::dispatch::release(&Driver(state.storage().sql()), &batch.tickets)
            .map_err(|_| unavailable())?;
        return Err(unavailable());
    }
    worker::console_log!(
        "dispatch.published count={} owner={}",
        batch.tickets.len(),
        if owner.is_some() {
            "school"
        } else {
            "platform"
        }
    );
    Ok(())
}

/// A delivery outage must not turn a committed business operation into a client error.
pub(super) async fn signal(env: &Env, state: &State, owner: Option<&SchoolId>) -> Result<()> {
    if publish(env, state, owner).await.is_err() {
        worker::console_error!("dispatch.publish_failed");
        wake_before(state, 2_000).await?;
    }
    Ok(())
}

/// The alarm was armed before the business transaction. Preserve its committed
/// response even if both publication and the attempt to advance the alarm fail.
pub(super) async fn after_commit(env: &Env, state: &State, owner: Option<&SchoolId>) {
    if signal(env, state, owner).await.is_err() {
        worker::console_error!("dispatch.wake_failed");
    }
}

/// On pause, transfer the obligation back to the durable outbox before
/// acknowledging the queue ticket. Never reserve another provider attempt.
pub(super) async fn defer(state: &State, mut req: Request) -> Result<Response> {
    wake_before(state, 60_000).await?;
    let ticket: String = req.json().await?;
    edaya_sqlite::dispatch::release(&Driver(state.storage().sql()), &[ticket])
        .map_err(|_| unavailable())?;
    Response::empty()
}

pub(super) async fn quarantine(state: &State, mut req: Request) -> Result<Response> {
    let ticket: String = req.json().await?;
    edaya_sqlite::dispatch::quarantine(&Driver(state.storage().sql()), &ticket)
        .map_err(|_| unavailable())?;
    Response::empty()
}

pub(super) async fn platform(object: &Platform, mut req: Request) -> Result<Response> {
    match req.path().as_str() {
        RECOVER => {
            signal(&object.env, &object.state, None).await?;
            Response::empty()
        }
        CLAIM => {
            let ticket: String = req.json().await?;
            let secret = object
                .env
                .secret("EDAYA_INVITATION_SECRET")
                .ok()
                .map(|s| s.to_string());
            let mail = edaya_sqlite_do::transaction(&object.state, move |db| {
                let repo = PlatformStore::new(db);
                match repo.invitation_ticket(&ticket)? {
                    Some(Invitation::Profile(school, id)) => Ok(Some(Mail::Profile(school, id))),
                    Some(Invitation::Administration(key)) => {
                        let vault = edaya_http::invitation::Security(secret.as_deref());
                        edaya_platform::services::onboarding::invitation::claim_mail(
                            &repo,
                            &vault,
                            now(),
                            Some(&key),
                        )
                        .map(|work| work.map(Mail::Administration))
                    }
                    None => Ok(None),
                }
            })
            .await
            .map_err(|_| unavailable())?;
            Response::from_json(&mail)
        }
        _ => reply(Err(Error::Missing)),
    }
}

pub(super) async fn call(
    env: &Env,
    school: Option<&SchoolId>,
    path: &str,
    body: impl serde::Serialize,
) -> Result<Response> {
    let stub = match school {
        Some(id) => env
            .durable_object("SCHOOL_NOTIFICATIONS")?
            .get_by_name(&Key::SchoolNotifications(id.as_str().to_owned()).name())?,
        None => env
            .durable_object("PLATFORM")?
            .get_by_name(&Key::Platform.name())?,
    };
    let response = internal_at(stub, path, serde_json::to_string(&body)?).await?;
    if response.status_code() != 200 {
        return Err(unavailable());
    }
    Ok(response)
}

pub(super) async fn pace(env: &Env, method: &str, attempt: &str) -> Result<()> {
    let mut reply = partition::send(
        env,
        Key::DeliveryLimiter(method.into(), "primary".into()),
        partition::Command::Quota(attempt.to_owned()),
    )
    .await?;
    if reply.status_code() != 200 {
        return Err(unavailable());
    }
    let due = reply.json::<i64>().await?;
    let delay = due - now().timestamp_millis();
    if delay > 0 {
        worker::Delay::from(std::time::Duration::from_millis(delay as u64)).await
    }
    Ok(())
}

async fn process(env: &Env, job: &Job) -> Result<&'static str> {
    if !providers::available(env) || paused(env) {
        return Err(unavailable());
    }
    let mut response = call(env, job.school.as_ref(), CLAIM, &job.ticket).await?;
    if let Some(id) = &job.school {
        return notifications::deliver(env, id, response.json().await?).await;
    }
    match response.json::<Option<Mail>>().await? {
        Some(Mail::Administration(work)) => invitation::deliver(env, work).await,
        Some(Mail::Profile(school, id)) => link::deliver(env, school, id).await,
        None => Ok("stale"),
    }
}

pub(super) async fn consume(batch: worker::MessageBatch<Value>, env: Env) -> Result<()> {
    let queue = batch.queue();
    futures_util::stream::iter(batch.messages()?)
        .for_each_concurrent(4, |message| {
            let env = &env;
            let queue = &queue;
            async move {
                let Ok(job) = serde_json::from_value::<Job>(message.body().clone()) else {
                    worker::console_error!("dispatch.invalid_message");
                    message.retry();
                    return;
                };
                if paused(env) {
                    if call(env,job.school.as_ref(),DEFER,&job.ticket).await.is_ok(){
                        message.ack();
                    } else {message.retry();}
                    return
                }
                let start = now().timestamp_millis();
                let age = start - message.timestamp().as_millis() as i64;
                match process(env, &job).await {
                    Ok(outcome) => {
                        worker::console_log!("dispatch.completed queue={} outcome={} wait_ms={} work_ms={} attempt={}",queue,outcome,age,now().timestamp_millis()-start,message.attempts());
                        message.ack();
                    }
                    Err(_) => {
                        if message.attempts() >= MAX_ATTEMPTS && !paused(env) {
                            let held = call(env,job.school.as_ref(),QUARANTINE,&job.ticket).await.is_ok();
                            worker::console_error!("dispatch.dead_letter queue={} held={}",queue,held);
                        } else {
                            worker::console_error!("dispatch.retry queue={} attempt={} wait_ms={}",queue,message.attempts(),age);
                        }
                        message.retry();
                    }
                }
            }
        }).await;
    Ok(())
}

pub(super) enum MailOutcome {
    Sent,
    Failed,
    Uncertain,
}
impl MailOutcome {
    pub(super) fn label(&self) -> &'static str {
        match self {
            Self::Sent => "sent",
            Self::Failed => "failed",
            Self::Uncertain => "uncertain",
        }
    }
}

pub(super) async fn invite(env: &Env, message: Value) -> MailOutcome {
    let method = if message["contactChannel"] == "phone" {
        "whatsapp"
    } else {
        "email"
    };
    // An invitation token is unsealed only once. Retry a confirmed throttle
    // in this invocation only. Ambiguous provider outcomes cannot be replayed.
    for attempt in 0..=1 {
        if pace(env, method, &edaya_sqlite::generate_id())
            .await
            .is_err()
        {
            return MailOutcome::Failed;
        }
        let Err(error) = providers::invite(env, &message).await else {
            return MailOutcome::Sent;
        };
        use domain::notifications::dispatch::Acknowledgment;
        match providers::failure(error) {
            Acknowledgment::Retry if attempt == 0 => {
                worker::Delay::from(std::time::Duration::from_secs(5)).await
            }
            Acknowledgment::Retry | Acknowledgment::Rejected => return MailOutcome::Failed,
            _ => return MailOutcome::Uncertain,
        }
    }
    MailOutcome::Failed
}
