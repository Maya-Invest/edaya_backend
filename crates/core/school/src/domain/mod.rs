//! School entities, validation, state transitions and access policies.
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

#[cfg(test)]
mod tests;

pub use academics::catalog::{AcademicYear, School};
pub use access::membership::*;
use edaya_kernel::serialize_instant;
pub use edaya_kernel::{
    AcademicSubjectId, ActorId, ClassId, EnrollmentId, Error, GradeId, Instant, LessonId,
    OfferingId, Result, SchoolId, SheetId, StudentId, SubjectId, YearId, request_id,
};
pub use enrollment::{
    CloseEnrollment, CloseReason, Decision, End, Enroll, Enrollment, Graduate, Progression,
    Promotion, RecordDecision, Status, Transfer,
};
pub use people::students::*;
use serde::{Deserialize, Serialize};
