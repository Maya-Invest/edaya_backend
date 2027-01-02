//! The compiler extracts writable columns from the reviewed SQLite DDL. Row
//! envelopes never contain SQL. Project parents before children, and prune in
//! the opposite order, leaving each aggregate's authoritative rows untouched.
use super::*;

mod installation;
mod publication;
mod selection;

pub use publication::ROWS;

struct Table {
    name: &'static str,
    authority: Owner,
    cols: &'static [&'static str],
    all: &'static [&'static str],
    keys: &'static [&'static str],
}
include!(concat!(env!("OUT_DIR"), "/tables.rs"));
pub const WATCH: &str = include_str!(concat!(env!("OUT_DIR"), "/watch.sql"));

impl<D: Sql> Partition<'_, D> {
    pub fn versions(&self) -> Result<Value> {
        self.one(
            "SELECT json_group_object(resource,revision) AS doc FROM object_versions",
            &[],
        )?
        .ok_or(Error::Storage)
    }
    /// Approved import groups can affect more than one owner. Advance one
    /// generation with the group transaction, never with an individual row.
    pub fn imported(&self) -> Result<()> {
        if !matches!(self.key, Key::School(_)) {
            return Err(Error::Forbidden);
        }
        self.db.execute("INSERT INTO object_versions VALUES('_import',1) ON CONFLICT(resource) DO UPDATE SET revision=revision+1",&[])?;
        self.db.execute("UPDATE object_subscriptions SET dirty=1 WHERE scope='school' AND (substr(target,4) LIKE '{\"schoolYear\":%' OR substr(target,4) LIKE '{\"schoolFinance\":%' OR substr(target,4) LIKE '{\"schoolAnalytics\":%')",&[])
    }
    /// The school calendar spans years, while an occurrence and its sheet
    /// must always be installed together in the affected year.
    pub fn scheduled(&self, year: &str) -> Result<()> {
        let Key::School(id) = self.key else {
            return Err(Error::Forbidden);
        };
        let target = Key::SchoolYear(id.clone(), year.into());
        self.key.check_peer(&target)?;
        self.db.execute("INSERT INTO object_versions VALUES(?,1) ON CONFLICT(resource) DO UPDATE SET revision=revision+1", &[&format!("schedule/{year}")])?;
        self.db.execute(
            "UPDATE object_subscriptions SET dirty=1 WHERE target=? AND scope='school'",
            &[&target.name()],
        )
    }
}
