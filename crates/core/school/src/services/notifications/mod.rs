//! Project committed school actions into the inbox in the same transaction.
//! Only the delivery transport runs outside that transaction.

use crate::{
    domain::{
        communications::{Content, Locale, Recipient, conversation::Destination, render_inbox},
        notifications::dispatch::{Context, Scope},
        school_life::attendance::{Mark, Record},
        *,
    },
    ports::{communications::Communications, notifications::Notifications},
    services::{Selection, current_session},
};
use std::{collections::BTreeMap, slice::from_ref};

mod classroom;
pub mod delivery;
pub mod dispatch;
mod messages;
pub mod messaging;
mod publisher;
mod reminders;
mod surveys;

use publisher::{Audience, Publisher, Vars};

pub use publisher::{conversation_notice, materialize};
