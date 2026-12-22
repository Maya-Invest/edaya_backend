//! Import templates, validation, execution and exports.
use crate::domain::{Instant, Result, YearId, imports::*};
use crate::ports::{
    academics::{Curriculum, TeachingWrites},
    access::Profiles,
    people::StaffWrites,
};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// The fields needed to authorize a batch and count its outcomes without
/// loading raw cells, drafts, previous records or correction reports.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RowSummary {
    #[serde(rename = "type")]
    pub kind: ImportKind,
    pub target_id: String,
    pub resolved_references: Option<Links>,
    pub outcome: Outcome,
    pub result: Option<Value>,
}

pub trait Imports: Profiles + Curriculum + StaffWrites + TeachingWrites {
    fn remove_import_link(&self, guardian: &str, id: &str) -> Result<()>;
    fn reserve_upload(&self, batch: &str, revision: &str, at: Instant) -> Result<()>;
    fn bind_upload(&self, batch: &str, revision: &str) -> Result<()>;
    fn import_id(&self) -> String;
    fn fingerprint(&self, v: &Value) -> Result<String>;
    fn import_batch(&self, id: &str) -> Result<Option<Batch>>;
    fn import_history(&self, before: Option<&str>, limit: u32) -> Result<Vec<Batch>>;
    fn import_running(&self) -> Result<Option<Batch>>;
    fn save_batch(&self, b: &Batch) -> Result<()>;
    /// All file revisions in ascending revision order.
    fn import_files(&self, id: &str) -> Result<Vec<FileRevision>>;
    fn import_file_kinds(&self, id: &str) -> Result<Vec<ImportKind>>;
    fn insert_file(&self, file: &FileRevision) -> Result<()>;
    fn import_rows(&self, id: &str) -> Result<Vec<Row>>;
    /// First pending row per kind, ordered within each kind by row ID.
    fn import_heads(&self, batch: &str) -> Result<Vec<Row>>;
    /// Capacity and distinct seats occupied or requested by this batch.
    fn import_class_load(
        &self,
        batch: &str,
        year: &YearId,
        class: &str,
    ) -> Result<Option<(u64, u64)>>;
    /// Recheck a human target by reviewed ID and canonical identifier.
    fn import_people(&self, kind: ImportKind, target: &str, identifier: &str)
    -> Result<Vec<Value>>;
    fn import_row(&self, batch: &str, id: &str) -> Result<Option<Row>>;
    fn import_summaries(&self, batch: &str) -> Result<Vec<RowSummary>>;
    /// Count rows belonging to the specified active file revisions.
    fn import_row_count(&self, batch: &str, revisions: &[&str]) -> Result<usize>;
    fn import_file_rows(&self, batch: &str, file: &str) -> Result<Vec<Row>>;
    fn save_rows(&self, rows: &[Row], at: Instant) -> Result<()>;
    fn import_progress(&self, id: &str) -> Result<(u32, Option<String>)>;
    fn import_identity(&self, k: ImportKind, key: &str) -> Result<Option<Identity>>;
    fn import_identities(
        &self,
        kind: ImportKind,
        keys: &[&str],
    ) -> Result<HashMap<String, Identity>>;
    fn reserve_identities(&self, rows: &[&Row]) -> Result<()>;
    fn bind_identity(&self, row: &Row) -> Result<()>;
    fn import_outcomes(&self, keys: &[(&str, &str)]) -> Result<HashMap<String, Row>>;
    fn save_outcome(&self, r: &Row) -> Result<()>;
    fn approved_preview(&self, id: &str, rev: u32) -> Result<Option<String>>;
    fn save_approval(&self, b: &Batch) -> Result<()>;
    fn import_records(&self, key: &str, year: &YearId) -> Result<Vec<Value>>;
    /// Annual profiles and active enrollments for one export page.
    fn import_person_records(
        &self,
        key: &str,
        year: &YearId,
        people: &[&str],
    ) -> Result<Vec<Value>>;
    fn import_page(
        &self,
        kind: ImportKind,
        year: &YearId,
        after: Option<&str>,
        limit: usize,
    ) -> Result<Vec<Value>>;
    fn import_targets(
        &self,
        kind: ImportKind,
        year: &YearId,
        ids: &[&str],
    ) -> Result<HashSet<String>>;
}
