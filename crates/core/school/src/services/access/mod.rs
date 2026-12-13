//! The caller supplies a single school transaction for edits, re-resolution
//! and replacement of effective grants. Preview paths never invoke a write port.

use crate::{
    domain::{
        academics::{
            catalog::{Grade, StaffMember},
            teaching::Subject,
        },
        access::{authorization::Actor, *},
        *,
    },
    ports::access::Access,
};
use std::collections::HashMap;

mod assignments;
mod permissions;
pub mod quick_code;
pub mod session;
pub mod support;

use permissions::Targets;

pub use assignments::{Manager, assignments, bindings, defaults, manual, profiles};
pub use permissions::{labels, render_grants};
