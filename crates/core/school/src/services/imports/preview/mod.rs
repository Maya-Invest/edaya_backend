use super::*;
use crate::domain::imports::ImportKind::*;
use crate::domain::{
    StudentId,
    academics::teaching::RegisterTeacher,
    people::{staff::Register, *},
};
use std::collections::{BTreeMap, BTreeSet};
type Check<T> = std::result::Result<T, Issue>;
type Records = BTreeMap<String, Value>;
type Index = HashMap<String, BTreeSet<String>>;

mod preparation;
mod projection;
mod references;
mod resolution;
mod review;
mod validation;

pub(super) use projection::{REL, annual, instants, pick, project, registration, remove};
use projection::{construct, day, link};
pub(super) use references::Facts;
use references::normalized_key;
pub use resolution::{Resolution, candidates, resolve};
pub(super) use review::capacity;
use review::review;
pub use validation::{confirm, validate};
