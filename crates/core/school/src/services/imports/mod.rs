//! Import templates, validation, execution and exports.

use crate::{
    domain::{
        ActorId, Error, Instant, Kind, Principal, Result, SchoolId, YearId,
        access::authorization::{Actor, imports as auth},
        imports::*,
    },
    ports::imports::Imports,
    services::Session,
};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

macro_rules! decode {
    ($v:expr) => {
        serde_json::from_value($v).map_err(|_| Error::Invalid("Invalid import fields"))?
    };
}

mod batch_access;
mod commands;
mod execute;
mod output;
mod preview;
mod queries;

use batch_access::{batch, date, year};
use preview::Facts;

pub use commands::{authorize, cancel, create, settings, submit};
pub use execute::{advance, failed};
pub use output::{export, report, template};
pub use preview::{Resolution, candidates, confirm, resolve, validate};
pub use queries::{detail, history, status};
