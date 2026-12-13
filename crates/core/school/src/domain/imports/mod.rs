//! School import plans use JSON-shaped values because their columns are versioned data.
//! Commands and authorization always dispatch on the closed ImportKind enum.

use crate::domain::{ActorId, Assurance, Error, Instant, Result, SchoolId, SubjectId, YearId};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap},
    sync::OnceLock,
};

mod batch;
mod cells;
mod templates;

pub use batch::{
    Approval, Batch, Collection, Column, Counts, Detail, FileRevision, Identity, ImportKind, Issue,
    Line, Links, Mode, Outcome, Parsed, Row, Source, State, Table, Template, Upload, violation,
};
pub use cells::*;
