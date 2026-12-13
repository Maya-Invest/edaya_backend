//! A binding is a user's selection. Only resolved grants convey authority.

use crate::domain::{academics::academic, *};
use std::collections::{HashMap, HashSet};

mod assignments;
pub mod authorization;
mod grants;
pub mod membership;
pub mod quick_code;
mod resolution;
mod roles;
mod scopes;

pub use assignments::{Apply, Assign, Change, Configure, Detach, Reorder, Revoke, Select};
pub use grants::{Resolved, Warning};
pub use resolution::{DisplayItem, DisplayScope, Item, Notice, Render, Report, Selections, State};
pub use roles::{Binding, Defaults, Definition, Manual, Policy, Role, Rules};
pub use scopes::{grain, invalid, selections, unique, unknown};
