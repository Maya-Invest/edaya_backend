//! Announcements, conversations and communication settings.

use crate::domain::{
    academics::catalog,
    notifications::delivery::{Message, Status, Summary},
    people::intake::nullable,
    *,
};
use std::collections::BTreeMap;

struct Entry {
    key: &'static str,
    field: &'static str,
    text: [[&'static str; 4]; 2],
}

mod announcements;
pub mod conversation;
mod settings;
mod wording;

use announcements::conflict;

pub use announcements::{
    Amend, Announcement, Audience, Contact, Create, Priority, Publish, Recipient, Stage, Target,
    TargetInput, component,
};
pub use settings::*;
