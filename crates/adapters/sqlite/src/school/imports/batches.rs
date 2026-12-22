use super::{identities, records, rows};
use crate::{
    Sql, Store,
    common::{digest, encode},
};
use edaya_school::domain::{Error, Instant, Result, YearId, imports::*};
use edaya_school::ports::imports::{Imports, RowSummary};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

impl<D: Sql> Imports for Store<D> {
    fn remove_import_link(&self, guardian: &str, id: &str) -> Result<()> {
        self.0.execute(
            "DELETE FROM guardian_links WHERE guardian=? AND id=?",
            &[guardian, id],
        )
    }
    fn reserve_upload(&self, batch: &str, revision: &str, at: Instant) -> Result<()> {
        crate::partition::uploads::reserve(&self.0, batch, revision, at.timestamp_millis())
    }
    fn bind_upload(&self, batch: &str, revision: &str) -> Result<()> {
        crate::partition::uploads::finish(&self.0, batch, revision)
    }
    fn import_id(&self) -> String {
        uuid::Uuid::new_v4().to_string()
    }
    fn fingerprint(&self, v: &Value) -> Result<String> {
        digest(v)
    }
    fn import_batch(&self, id: &str) -> Result<Option<Batch>> {
        Ok(self
            .query("SELECT doc FROM import_batches WHERE id=?", &[id])?
            .pop())
    }
    fn import_history(&self, before: Option<&str>, limit: u32) -> Result<Vec<Batch>> {
        let size = limit.to_string();
        match before {
            None | Some("") => self.query(
                "SELECT doc FROM import_batches ORDER BY doc->>'$.createdAt' DESC,id DESC LIMIT ?",
                &[&size],
            ),
            Some(cursor) => self.query(include_str!("sql/history.sql"), &[cursor, &size]),
        }
    }
    fn import_running(&self) -> Result<Option<Batch>> {
        Ok(self.query(
            "SELECT doc FROM import_batches WHERE doc->>'$.state'='running' ORDER BY rowid LIMIT 1",
            &[],
        )?.pop())
    }
    fn save_batch(&self, b: &Batch) -> Result<()> {
        self.0.execute(
            "INSERT INTO import_batches(id,doc) VALUES(?,?)
             ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",
            &[&b.id, &encode(b)?],
        )
    }
    fn import_files(&self, id: &str) -> Result<Vec<FileRevision>> {
        self.query(
            "SELECT doc FROM import_files WHERE batch=? ORDER BY doc->>'$.revision',id",
            &[id],
        )
    }
    fn import_file_kinds(&self, id: &str) -> Result<Vec<ImportKind>> {
        self.query(
            "SELECT DISTINCT doc->'$.type' AS doc FROM import_files WHERE batch=?",
            &[id],
        )
    }
    fn insert_file(&self, file: &FileRevision) -> Result<()> {
        self.0.execute(
            "INSERT INTO import_files(id,batch,doc) VALUES(?,?,?)",
            &[&file.id, &file.batch_id, &encode(file)?],
        )
    }
    fn import_rows(&self, id: &str) -> Result<Vec<Row>> {
        self.query(
            "SELECT doc FROM import_rows WHERE batch=? ORDER BY id",
            &[id],
        )
    }
    fn import_heads(&self, batch: &str) -> Result<Vec<Row>> {
        self.query(include_str!("sql/heads.sql"), &[batch])
    }
    fn import_class_load(
        &self,
        batch: &str,
        year: &YearId,
        class: &str,
    ) -> Result<Option<(u64, u64)>> {
        Ok(self
            .query(
                include_str!("sql/class_load.sql"),
                &[batch, year.as_str(), class],
            )?
            .pop())
    }
    fn import_people(
        &self,
        kind: ImportKind,
        target: &str,
        identifier: &str,
    ) -> Result<Vec<Value>> {
        records::matching_people(self, kind, target, identifier)
    }
    fn import_row(&self, batch: &str, id: &str) -> Result<Option<Row>> {
        Ok(self
            .query(
                "SELECT doc FROM import_rows WHERE batch=? AND id=?",
                &[batch, id],
            )?
            .pop())
    }
    fn import_summaries(&self, batch: &str) -> Result<Vec<RowSummary>> {
        self.query(include_str!("sql/summaries.sql"), &[batch])
    }
    fn import_row_count(&self, batch: &str, revisions: &[&str]) -> Result<usize> {
        if revisions.is_empty() {
            return Ok(0);
        }
        self.query(
            "SELECT CAST(count(*) AS TEXT) AS doc FROM import_rows
             WHERE batch=?1 AND doc->>'$.source.revisionId' IN (SELECT value FROM json_each(?2))",
            &[batch, &encode(&revisions)?],
        )?
        .pop()
        .ok_or(Error::Storage)
    }
    fn import_file_rows(&self, batch: &str, file: &str) -> Result<Vec<Row>> {
        self.query(
            "SELECT doc FROM import_rows WHERE batch=? AND doc->>'$.source.fileId'=? ORDER BY id",
            &[batch, file],
        )
    }
    fn save_rows(&self, rows: &[Row], at: Instant) -> Result<()> {
        rows::save(self, rows, at)
    }
    fn import_progress(&self, id: &str) -> Result<(u32, Option<String>)> {
        self.one(
            "SELECT json_array(version,progress_at) AS doc FROM import_batches WHERE id=?",
            id,
        )
    }
    fn import_identity(&self, k: ImportKind, key: &str) -> Result<Option<Identity>> {
        Ok(self.query(
            "SELECT json_object('targetId',target,'bound',json(iif(bound=1,'true','false'))) AS doc
             FROM import_sources WHERE kind=? AND source=?",
            &[k.name(),key],
        )?.pop())
    }
    fn import_identities(
        &self,
        kind: ImportKind,
        keys: &[&str],
    ) -> Result<HashMap<String, Identity>> {
        identities::lookup(self, kind, keys)
    }
    fn reserve_identities(&self, rows: &[&Row]) -> Result<()> {
        identities::reserve(self, rows)
    }
    fn bind_identity(&self, r: &Row) -> Result<()> {
        if self
            .import_identity(r.kind, &r.source_key)?
            .is_some_and(|i| i.bound && i.target_id != r.target_id)
        {
            return Err(violation("IMPORT_IDENTITY_CONFLICT"));
        }
        self.0.execute(
            "INSERT INTO import_sources(kind,source,target,bound) VALUES(?,?,?,1)
             ON CONFLICT(kind,source) DO UPDATE SET target=excluded.target,bound=1",
            &[r.kind.name(), &r.source_key, &r.target_id],
        )
    }
    fn import_outcomes(&self, keys: &[(&str, &str)]) -> Result<HashMap<String, Row>> {
        identities::outcomes(self, keys)
    }
    fn save_outcome(&self, r: &Row) -> Result<()> {
        self.0.execute(
            "INSERT INTO import_outcomes(row_id,digest,doc) VALUES(?,?,?)",
            &[&r.id, &r.input_digest, &encode(r)?],
        )
    }
    fn approved_preview(&self, id: &str, rev: u32) -> Result<Option<String>> {
        Ok(self
            .0
            .documents(
                "SELECT digest AS doc FROM import_approvals WHERE batch=? AND revision=?",
                &[id, &rev.to_string()],
            )?
            .pop())
    }
    fn save_approval(&self, b: &Batch) -> Result<()> {
        self.0.execute(
            "INSERT INTO import_approvals(batch,revision,digest) VALUES(?,?,?)",
            &[
                &b.id,
                &b.revision.to_string(),
                b.preview_digest.as_deref().ok_or(Error::Storage)?,
            ],
        )
    }
    fn import_records(&self, key: &str, year: &YearId) -> Result<Vec<Value>> {
        records::list(self, key, year, None, None)
    }
    fn import_person_records(
        &self,
        key: &str,
        year: &YearId,
        people: &[&str],
    ) -> Result<Vec<Value>> {
        records::people(self, key, year, people)
    }
    fn import_page(
        &self,
        kind: ImportKind,
        year: &YearId,
        after: Option<&str>,
        limit: usize,
    ) -> Result<Vec<Value>> {
        records::list(self, kind.name(), year, after, Some(limit))
    }
    fn import_targets(
        &self,
        kind: ImportKind,
        year: &YearId,
        ids: &[&str],
    ) -> Result<HashSet<String>> {
        records::targets(self, kind, year, ids)
    }
}
