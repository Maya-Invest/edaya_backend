//! School entry points. Drivers identify the operation. The use case owns
//! transactional effects and the intent to publish committed work.
use edaya_school::{
    domain::{Instant, Result},
    ports::{access::Profiles, notifications::Notifications, read_models::SchoolChanges},
    services::{Scope, Session},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Placement,
    ChangeBilling,
    Grade,
    Feedback,
    Issue,
    Import,
    Attachment,
    Invitation,
    Link,
    EditTeacher,
    Other,
}
#[derive(Clone, Copy)]
pub struct Operation {
    pub action: Action,
    pub public: bool,
    pub query: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    WakeImport,
    Signal,
    CheckProjection,
    PublishMembership,
    PublishInvitations,
}

impl Operation {
    pub fn execute<T>(
        self,
        repo: &(impl Profiles + Notifications),
        scope: Scope<'_>,
        apply: impl FnOnce(&Session) -> Result<T>,
    ) -> Result<T> {
        // Placement already finishes its own notifications in enrollment::change.
        if self.query || self.action == Action::Placement {
            apply(&scope.authorize(repo)?)
        } else {
            scope.command(repo, apply)
        }
    }

    /// Only the primary school owner records usage. It commits with the command.
    pub fn on_primary<T>(
        self,
        repo: &impl SchoolChanges,
        at: Instant,
        apply: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        let value = apply()?;
        if self.public {
            repo.seen(at)?;
        }
        Ok(value)
    }

    fn dispatch(self, enabled: bool) -> bool {
        self.public && !self.query && self.action != Action::EditTeacher && enabled
    }

    /// Arm recovery before the transaction so lost acknowledgements are safe.
    pub fn recovery_ms(self, enabled: bool) -> Option<i64> {
        use Action::*;
        if self.dispatch(enabled) {
            return Some(200);
        }
        match self.action {
            Issue | Import => Some(200),
            Grade | Feedback | Placement | ChangeBilling => Some(2000),
            Invitation | Link | Attachment => Some(30000),
            _ => None,
        }
    }

    pub async fn after_commit<E>(
        self,
        enabled: bool,
        mut emit: impl AsyncFnMut(Effect) -> std::result::Result<(), E>,
    ) -> std::result::Result<(), E> {
        // The recovery alarm can run while confirmation is still committing.
        // Rearm before notification work. Internal upload authorization uses
        // the same action but starts no work.
        if self.action == Action::Import && self.public && !self.query {
            emit(Effect::WakeImport).await?;
        }
        if self.dispatch(enabled) {
            emit(Effect::Signal).await?;
        }
        if self.public {
            emit(Effect::CheckProjection).await?;
        }
        match self.action {
            Action::Link => emit(Effect::PublishMembership).await?,
            Action::Invitation => emit(Effect::PublishInvitations).await?,
            _ => {}
        }
        Ok(())
    }
}
