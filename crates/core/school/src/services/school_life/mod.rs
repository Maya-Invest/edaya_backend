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

pub fn check_event_ids<'a>(ids: impl IntoIterator<Item = Option<&'a str>>) -> Result<()> {
    let mut unique = std::collections::HashSet::new();
    for id in ids {
        let id = id.ok_or(Error::Invalid("Missing event ID"))?;
        if !unique.insert(id.trim()) {
            return Err(Error::Forbidden);
        }
    }
    Ok(())
}
