//! School setup, invitations, ownership transfers and account linking.

use crate::domain::{
    academics::{academic, catalog::*},
    *,
};
use chrono::NaiveDate;
use std::collections::{HashMap, HashSet};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

mod calendar;
pub use edaya_kernel::onboarding::{Admission, Sealed, claims, conflict, replay_conflict};
pub mod curriculum;
mod invitations;
pub mod link;
mod registration;

use invitations::member;

pub use invitations::check_invites;
pub use registration::{
    CalendarDraft, Command, Created, Draft, Invite, PeriodDraft, Phase, Preset, Provisioned,
    Registration, Roles, StaffSummary, ci,
};
