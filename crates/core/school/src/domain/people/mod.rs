//! Students, guardians, staff, registration and annual records.

use crate::domain::{
    people::family::{Change, Guardian, enabled},
    *,
};
use unicode_normalization::UnicodeNormalization;

pub mod family;
mod identifiers;
pub mod intake;
mod registration;
pub mod staff;
pub mod students;

pub(in crate::domain) use identifiers::{identifier, optional_instant, preserve_identifier};
pub use registration::{RegisterGuardian, RegisterStudent, UpdateStudent};
