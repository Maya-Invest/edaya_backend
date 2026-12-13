//! All changes run in the school's transaction, including launch and publication.

use crate::{
    domain::{academics::teaching, access::authorization::Actor, feedback::*, *},
    ports::feedback::{Command, Feedback},
};
use std::collections::HashSet;

mod audience;
mod campaign_access;
mod campaigns;
mod reads;
mod responses;
mod scheduler;

use campaign_access::{MANAGE, active, evaluated, frozen, round, save_id, target, template};
use campaigns::transition;
use responses::enrolled;

pub use audience::preview;
pub use campaigns::{Edit, change_campaign, edit_template};
pub use reads::*;
pub use responses::{moderate, submit};
pub use scheduler::advance;
