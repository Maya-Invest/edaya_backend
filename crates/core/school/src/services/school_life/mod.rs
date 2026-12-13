//! Attendance, justifications, incidents, logbooks, health and notes.

use crate::{
    domain::{academics::catalog, access::authorization::Actor, school_life::*, *},
    ports::{read_models::YearScopes, school_life::SchoolLife},
    services::read_models::records,
};

pub mod attendance;
mod events;
pub mod incidents;
pub mod logbook;
pub mod register;
mod student_notes;

pub use events::{calendar, delete_event, save_event};
pub use student_notes::{create, edit, health, notes, upsert, with_authors};
