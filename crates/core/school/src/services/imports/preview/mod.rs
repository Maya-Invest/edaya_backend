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

impl<'a, R: Imports> Facts<'a, R> {
    /// A single person can only match the reviewed ID or the supplied identifier.
    /// Keep the general reference lookup for other kinds and relationship groups.
    pub(super) fn for_execution(repo: &'a R, b: &'a Batch, group: &[Row]) -> Result<Self> {
        let [row] = group else {
            return Ok(Self::new(repo, b));
        };
        if !row.kind.human() {
            return Ok(Self::new(repo, b));
        }
        let identifier = identifier_key(&scalar(&row.values["identifier"]));
        let people = repo.import_people(row.kind, &row.target_id, &identifier)?;
        let mut facts = if people.is_empty() {
            Self::new(repo, b)
        } else {
            Self::for_export(repo, b, row.kind, &people)?
        };
        facts.cache(row.kind.name(), people);
        Ok(facts)
    }
}
