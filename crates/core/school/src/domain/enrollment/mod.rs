//! Placement, promotion and subject participation.

use crate::domain::*;

pub mod participation;
mod placement;

pub use placement::{
    CloseEnrollment, CloseReason, Decision, End, Enroll, Enrollment, Graduate, Progression,
    Promotion, RecordDecision, Status, Transfer,
};
