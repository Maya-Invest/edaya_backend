//! Attendance, justifications, incidents, logbooks, health and notes.

use crate::domain::{assessments::required, *};

pub mod attendance;
mod events;
pub mod incidents;
pub mod logbook;
pub mod register;
mod student_notes;

use student_notes::clean;

pub use events::CalendarEntry;
pub use student_notes::{CreateNote, EditNote, Health, Note, NoteQuery, WriteHealth};
