//! Platform transaction lifecycle and recovery. The driver supplies a
//! transaction result before any external publication is attempted.
use edaya_kernel::{Instant, Result, SubjectId};
use edaya_platform::ports::Operators;

#[derive(Clone, Copy)]
pub enum Operation {
    Invitations,
    PublishInvitations,
    Language,
    PublishSchool,
    Ownership,
    Retry,
    Schools,
    Other,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Effect {
    Invitations,
    Signal,
    Languages,
    Retries,
}
impl Operation {
    pub fn recovery_ms(self, mail: bool) -> Option<i64> {
        match self {
            Self::Invitations if mail => Some(2000),
            Self::Invitations | Self::Other => None,
            _ => Some(200),
        }
    }

    pub async fn complete<T, E>(
        self,
        outcome: Result<T>,
        audit: Audit<'_>,
        mail: bool,
        emit: impl AsyncFnOnce(Effect) -> std::result::Result<(), E>,
        wake: impl AsyncFnOnce(i64) -> std::result::Result<(), E>,
    ) -> std::result::Result<Completion<T>, E> {
        let audit_failed =
            crate::access::audit_rollback(audit.repo, audit.action, &outcome, audit.at).is_err();
        if outcome.is_ok() {
            match self {
                Self::Invitations | Self::PublishInvitations if mail => {
                    emit(Effect::Invitations).await?
                }
                Self::Language => {
                    if emit(Effect::Languages).await.is_err() {
                        wake(30000).await?;
                    }
                }
                _ => {}
            }
        }
        Ok(Completion {
            outcome,
            audit_failed,
        })
    }
}
pub struct Audit<'a> {
    pub repo: &'a dyn Operators,
    pub action: Option<(SubjectId, &'static str)>,
    pub at: Instant,
}
pub struct Completion<T> {
    pub outcome: Result<T>,
    pub audit_failed: bool,
}
pub async fn tick<E>(
    mut run: impl AsyncFnMut(Effect) -> std::result::Result<(), E>,
    mut wake: impl AsyncFnMut(i64) -> std::result::Result<(), E>,
) -> std::result::Result<(), E> {
    run(Effect::Signal).await?;
    for task in [Effect::Languages, Effect::Retries] {
        if run(task).await.is_err() {
            wake(30000).await?;
        }
    }
    Ok(())
}
