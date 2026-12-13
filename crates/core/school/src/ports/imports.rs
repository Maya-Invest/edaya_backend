//! Import templates, validation, execution and exports.
use crate::domain::{Instant, Result, YearId, imports::*};
use crate::ports::{
    academics::{Curriculum, TeachingWrites},
    access::Profiles,
    people::StaffWrites,
};
use serde_json::Value;

pub trait Imports: Profiles + Curriculum + StaffWrites + TeachingWrites {
    fn remove_import_link(&self, guardian: &str, id: &str) -> Result<()>;
    fn import_id(&self) -> String;
    fn fingerprint(&self, v: &Value) -> Result<String>;
    fn import_batch(&self, id: &str) -> Result<Option<Batch>>;
    fn import_history(&self, before: Option<&str>, limit: u32) -> Result<Vec<Batch>>;
    fn import_running(&self) -> Result<Option<Batch>>;
    fn save_batch(&self, b: &Batch) -> Result<()>;
    fn import_files(&self, id: &str) -> Result<Vec<FileRevision>>;
    fn insert_file(&self, file: &FileRevision) -> Result<()>;
    fn import_rows(&self, id: &str) -> Result<Vec<Row>>;
    fn save_rows(&self, rows: &[Row], at: Instant) -> Result<()>;
    fn import_progress(&self, id: &str) -> Result<(u32, Option<String>)>;
    fn import_identity(&self, k: ImportKind, key: &str) -> Result<Option<Identity>>;
    fn save_identity(&self, r: &Row, bound: bool) -> Result<()>;
    fn import_outcome(&self, r: &Row) -> Result<Option<Row>>;
    fn save_outcome(&self, r: &Row) -> Result<()>;
    fn approved_preview(&self, id: &str, rev: u32) -> Result<Option<String>>;
    fn save_approval(&self, b: &Batch) -> Result<()>;
    fn import_records(&self, key: &str, year: &YearId) -> Result<Vec<Value>>;
}
