//! School use cases. The caller supplies a transaction-scoped store.
pub mod academics;
pub mod access;
pub mod assessments;
pub mod communications;
pub mod corrections;
pub mod documents;
pub mod enrollment;
pub mod feedback;
pub mod finance;
pub mod imports;
pub mod notifications;
pub mod onboarding;
pub mod people;
pub mod read_models;
pub mod reporting;
pub mod school_life;
pub mod timetable;

pub use access::session::{
    Scope, Selection, Session, candidate_schools, current_session, identities, implicit_identity,
    order_profiles,
};

/// Finish a command's notification writes on the same transaction-scoped store.
pub fn command<T>(
    repo: &impl crate::ports::notifications::Notifications,
    now: crate::domain::Instant,
    apply: impl FnOnce() -> crate::domain::Result<T>,
) -> crate::domain::Result<T> {
    let value = apply()?;
    notifications::materialize(repo, now)?;
    Ok(value)
}
