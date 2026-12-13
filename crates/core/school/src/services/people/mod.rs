//! Students, guardians, staff, registration and annual records.

use crate::{
    domain::{
        academics::{catalog, teaching},
        access::authorization::Actor,
        people::{family::Guardian, *},
        *,
    },
    ports::people::{Creation, Registry},
};

pub mod family;
pub mod intake;
mod registration;
pub mod staff;

pub(crate) use registration::require_student_in_year;
pub use registration::{
    Edit, edit_student, register_guardian, register_staff, register_student, register_teacher,
    remove_guardian,
};
