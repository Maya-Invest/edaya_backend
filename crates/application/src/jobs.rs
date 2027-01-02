//! The host executes each step in its owning transaction and schedules the
//! earliest requested wake. Checkpoints only become actionable after rollback.
use edaya_kernel::{Instant, Result};
use edaya_school::{
    ports::{assessments::Grading, finance::Finance, notifications::Notifications},
    services::{assessments::grading, feedback, finance, notifications},
};

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum JobOutcome {
    Complete,
    Continue,
    ResumeAt(Instant),
    RetryAt(Instant),
}

impl JobOutcome {
    pub fn delay_ms(self, now: Instant) -> Option<i64> {
        match self {
            Self::Complete => None,
            Self::Continue => Some(1000),
            Self::ResumeAt(at) | Self::RetryAt(at) => Some((at - now).num_milliseconds().max(1)),
        }
    }
}
pub fn finance_step(
    repo: &(impl Finance + Notifications),
    at: Instant,
    attempt: impl FnOnce(String),
) -> Result<JobOutcome> {
    let more = if let Some(run) = repo.next_run()? {
        attempt(run.id);
        finance::advance(repo, at)?
    } else {
        false
    };
    notifications::materialize(repo, at)?;
    Ok(if more {
        JobOutcome::Continue
    } else {
        JobOutcome::Complete
    })
}
pub fn academic_step(
    repo: &(impl Grading + Notifications),
    at: Instant,
) -> Result<[JobOutcome; 2]> {
    let more = grading::advance(repo, at)?;
    let due = feedback::advance(repo, at)?;
    notifications::materialize(repo, at)?;
    Ok([
        if more {
            JobOutcome::Continue
        } else {
            JobOutcome::Complete
        },
        match due {
            Some(ms) => JobOutcome::ResumeAt(
                Instant::from_timestamp_millis(ms).ok_or(edaya_kernel::Error::Storage)?,
            ),
            None => JobOutcome::Complete,
        },
    ])
}
/// A new placement can arrive while Finance is being notified. Only confirm
/// the captured token after the destination has durably scheduled its work.
pub trait BillingWake {
    type Error;
    fn pending(&self) -> std::result::Result<Option<String>, Self::Error>;
    async fn notify(&self) -> std::result::Result<bool, Self::Error>;
    fn acknowledge(&self, token: &str) -> std::result::Result<(), Self::Error>;
}
pub async fn wake_billing<W: BillingWake>(host: &W) -> std::result::Result<JobOutcome, W::Error> {
    if let Some(token) = host.pending()? {
        if !host.notify().await? {
            return Ok(JobOutcome::Continue);
        }
        host.acknowledge(&token)?;
    }
    Ok(JobOutcome::Complete)
}

/// Scheduled work is independent of the per-Account projection alarms.
/// An interrupted transfer must not starve invitation delivery.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Recovery {
    Ownership,
    Invitations,
}
pub async fn recover<E>(
    mail_enabled: bool,
    mut run: impl AsyncFnMut(Recovery) -> std::result::Result<(), E>,
) -> Vec<Recovery> {
    use Recovery::*;
    let mut failed = vec![];
    for task in [Ownership, Invitations] {
        if (task != Invitations || mail_enabled) && run(task).await.is_err() {
            failed.push(task);
        }
    }
    failed
}

/// One alarm tick. Record retry deadlines as each step finishes so a subsequent
/// failure cannot lose an earlier wake. The host owns the physical timers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SchoolTask {
    Signal,
    Materialize,
    Imports,
    Billing,
    Documents,
    ReclaimImports,
    DisposeFiles,
    PublishSchool,
    PublishInvites,
}
pub async fn school_tick<E>(
    mut run: impl AsyncFnMut(SchoolTask) -> std::result::Result<bool, E>,
    mut wake: impl AsyncFnMut(i64) -> std::result::Result<(), E>,
) -> std::result::Result<(), E> {
    use SchoolTask::*;
    run(Signal).await?;
    let mut continuation_scheduled = false;
    for task in [Materialize, Imports, Billing, Documents] {
        let more = run(task).await?;
        if more && !continuation_scheduled {
            wake(1000).await?;
            continuation_scheduled = true;
        }
    }
    run(Signal).await?;
    for task in [ReclaimImports, DisposeFiles, PublishSchool, PublishInvites] {
        if run(task).await.is_err() {
            wake(if task == PublishSchool { 30000 } else { 60000 }).await?;
        }
    }
    Ok(())
}

/// The callback runs exactly one owner transaction. The only information
/// passed across rollback is the run id observed before the first write.
#[derive(Clone, Copy)]
pub enum OwnerJob {
    Finance,
    Academic,
}
pub struct Step {
    job: OwnerJob,
    attempted: std::rc::Rc<std::cell::Cell<Option<String>>>,
}
impl Step {
    pub fn execute(
        self,
        repo: &(impl Grading + Finance + Notifications),
        at: Instant,
    ) -> Result<[JobOutcome; 2]> {
        match self.job {
            OwnerJob::Finance => Ok([
                finance_step(repo, at, |id| self.attempted.set(Some(id)))?,
                JobOutcome::Complete,
            ]),
            OwnerJob::Academic => academic_step(repo, at),
        }
    }
}
pub struct FailedRun(String);
impl FailedRun {
    pub fn record(self, repo: &impl Finance, at: Instant) -> Result<()> {
        finance::mark_failed(repo, &self.0, at)
    }
}
pub async fn run_owner<E>(
    job: OwnerJob,
    transact: impl AsyncFnOnce(Step) -> std::result::Result<[JobOutcome; 2], E>,
    recover: impl AsyncFnOnce(FailedRun) -> std::result::Result<(), E>,
    clock: impl Fn() -> Instant,
    wake: impl AsyncFnOnce(i64) -> std::result::Result<(), E>,
) -> std::result::Result<(), E> {
    let attempted = std::rc::Rc::new(std::cell::Cell::new(None));
    match transact(Step {
        job,
        attempted: attempted.clone(),
    })
    .await
    {
        Ok(outcomes) => {
            let now = clock();
            if let Some(delay) = outcomes
                .into_iter()
                .filter_map(|out| out.delay_ms(now))
                .min()
            {
                wake(delay).await?;
            }
            Ok(())
        }
        Err(error) => {
            wake(1000).await?;
            let run = attempted.take().ok_or(error)?;
            recover(FailedRun(run)).await
        }
    }
}

/// Signal committed work before removing delivery details. Zero or absent
/// retention leaves the details untouched.
pub async fn notification_tick<E>(
    days: Option<u16>,
    signal: impl AsyncFnOnce() -> std::result::Result<(), E>,
    expire: impl AsyncFnOnce(std::num::NonZeroU16) -> std::result::Result<bool, E>,
) -> std::result::Result<JobOutcome, E> {
    signal().await?;
    if let Some(days) = days.and_then(std::num::NonZeroU16::new)
        && expire(days).await?
    {
        return Ok(JobOutcome::Continue);
    }
    Ok(JobOutcome::Complete)
}
