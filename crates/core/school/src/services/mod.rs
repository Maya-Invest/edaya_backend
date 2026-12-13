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
    Selection, Session, candidate_schools, current_session, identities, implicit_identity,
    order_profiles,
};
