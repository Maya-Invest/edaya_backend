#![forbid(unsafe_code)]
//! Common vocabulary and contracts exchanged between School and Platform.
//! No dependency on a business crate, runtime or storage implementation.
pub mod contact;
pub mod delivery;
mod identifiers;
pub mod onboarding;
pub mod policy;
mod principal;
pub mod projections;
pub mod support;

use chrono::{DateTime, Utc};
pub use identifiers::*;
pub use principal::{Assurance, Kind, Principal, TeacherScope};
use serde::Serialize;

pub type Instant = DateTime<Utc>;

pub fn serialize_instant<S: serde::Serializer>(
    at: &Instant,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    serializer.serialize_str(&at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    DroppedSubjects(Vec<Dropped>),
    Suspended,
    Unauthorized,
    Forbidden,
    Missing,
    Invalid(&'static str),
    Conflict(&'static str, String),
    Storage,
}

pub fn optional_instant<S: serde::Serializer>(
    at: &Option<Instant>,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    match at {
        Some(v) => serialize_instant(v, serializer),
        None => serializer.serialize_none(),
    }
}

#[derive(Debug, Serialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Dropped {
    pub subject_id: AcademicSubjectId,
    pub subject_name: String,
    pub enrollment_id: String,
}

/// Directory entries are hints. Only a school can confirm membership.
pub trait Directory {
    fn candidates(&self, subject: &SubjectId) -> Result<Vec<SchoolId>>;
}
