use crate::{
    Profiles, Session, curriculum::Curriculum, staff::StaffWrites, teaching::TeachingWrites,
};
use edaya_authorization::{Actor, imports as auth};
use edaya_domain::{
    ActorId, Error, Instant, Kind, Principal, Result, SchoolId, YearId, imports::*,
};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
macro_rules! decode {
    ($v:expr) => {
        serde_json::from_value($v).map_err(|_| Error::Invalid("Invalid import fields"))?
    };
}
mod execute;
mod output;
mod preview;
pub use execute::{advance, failed};
pub use output::{export, report, template};
use preview::Facts;
pub use preview::{Resolution, candidates, confirm, resolve, validate};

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
fn year(repo: &impl Imports, y: &YearId) -> Result<()> {
    if !repo.has_year(y)? {
        return Err(violation("IMPORT_YEAR_INVALID"));
    }
    Ok(())
}
fn date(v: Option<String>) -> Result<Option<String>> {
    v.filter(|s| !s.is_empty())
        .map(|s| import_date(&s))
        .transpose()
}
pub fn create(
    repo: &impl Imports,
    a: &Actor,
    y: YearId,
    mode: Mode,
    first: Option<String>,
    at: Instant,
) -> Result<Batch> {
    auth::session(a)?;
    year(repo, &y)?;
    let p = a.profile();
    let b = Batch {
        id: repo.import_id(),
        school_id: p.school_id.clone(),
        academic_year_id: y,
        created_by_staff_id: p.actor_id.clone(),
        created_by_subject_id: p.subject_id.clone(),
        default_on_existing: mode,
        enrollment_effective_date: date(first)?,
        revision: 1,
        state: State::Draft,
        preview_digest: None,
        work_id: None,
        approval: None,
        created_at: at,
        updated_at: at,
    };
    repo.save_batch(&b)?;
    Ok(b)
}
fn batch(repo: &impl Imports, a: &Actor, id: &str, owner: bool) -> Result<Batch> {
    auth::session(a)?;
    let b = repo
        .import_batch(id)?
        .ok_or(violation("IMPORT_BATCH_NOT_FOUND"))?;
    if b.school_id != a.profile().school_id {
        return Err(Error::Forbidden);
    }
    if owner {
        auth::owner(a, &b)?
    }
    Ok(b)
}
pub fn settings(
    repo: &impl Imports,
    a: &Actor,
    id: &str,
    mode: Mode,
    first: Option<Option<String>>,
    at: Instant,
) -> Result<Batch> {
    let mut b = batch(repo, a, id, true)?;
    b.mutable()?;
    let date = match first {
        None => b.enrollment_effective_date.clone(),
        Some(s) => date(s)?,
    };
    if b.default_on_existing != mode || b.enrollment_effective_date != date {
        b.default_on_existing = mode;
        b.enrollment_effective_date = date;
        b.invalidate(at);
        repo.save_batch(&b)?;
    }
    Ok(b)
}
pub fn authorize(repo: &impl Imports, a: &Actor, q: &Upload) -> Result<Batch> {
    let b = batch(repo, a, &q.batch_id, true)?;
    b.mutable()?;
    auth::write(a, q.kind)?;
    Ok(b)
}
pub fn submit(
    repo: &impl Imports,
    a: &Actor,
    q: Upload,
    parsed: Parsed,
    sha: String,
    revision_id: String,
    at: Instant,
) -> Result<FileRevision> {
    let mut b = authorize(repo, a, &q)?;
    let headers = Headers::parse(q.kind, &parsed.headers)?;
    let files = repo.import_files(&b.id)?;
    if let Some(file) = files.iter().find(|f| {
        f.sha256 == sha && f.kind == q.kind && q.file_id.as_ref().is_none_or(|id| id == &f.file_id)
    }) {
        return Ok(file.clone());
    }
    let (file_id, revision) = if let Some(id) = q.file_id {
        let prior = files
            .iter()
            .rev()
            .find(|f| f.file_id == id && f.kind == q.kind)
            .ok_or(violation("IMPORT_FILE_REFERENCE_INVALID"))?;
        (id, prior.revision + 1)
    } else {
        (repo.import_id(), 1)
    };
    let file = FileRevision {
        storage_key: format!("schools/{}/imports/{}/{}", b.school_id, b.id, revision_id),
        id: revision_id,
        file_id,
        batch_id: b.id.clone(),
        school_id: b.school_id.clone(),
        kind: q.kind,
        template_version: q.kind.template().version,
        revision,
        file_name: q.file_name,
        sha256: sha,
        headers: parsed.headers,
        created_at: at,
    };
    let old = repo.import_rows(&b.id)?;
    if old
        .iter()
        .filter(|r| r.source.file_id != file.file_id)
        .count()
        + parsed.rows.len()
        > 10000
    {
        return Err(violation("IMPORT_BATCH_ROW_LIMIT"));
    }
    let previous: HashMap<_, _> = old
        .iter()
        .filter(|r| r.source.file_id == file.file_id)
        .map(|r| (r.id.as_str(), r))
        .collect();
    let mut seen = HashSet::new();
    let mut rows = Vec::new();
    for line in parsed.rows {
        let (raw, mut values, issues) = headers.cells(line.cells);
        let requested = scalar(&values["row_id"]);
        let prior = if requested.trim().is_empty() {
            None
        } else {
            Some(
                *previous
                    .get(requested.trim())
                    .ok_or(violation("IMPORT_ROW_ID_UNKNOWN"))?,
            )
        };
        let id = prior.map_or_else(|| repo.import_id(), |v| v.id.clone());
        if !seen.insert(id.clone()) {
            return Err(violation("IMPORT_ROW_ID_DUPLICATE"));
        }
        let source = scalar(&values["source_id"]);
        let source = source.trim();
        if source.encode_utf16().count() > 200 {
            return Err(violation("IMPORT_SOURCE_ID_INVALID"));
        }
        let source_key = if !source.is_empty() {
            format!("source:{source}")
        } else {
            prior.map_or_else(
                || format!("row:{}:{id}", file.file_id),
                |v| v.source_key.clone(),
            )
        };
        let identity = repo.import_identity(q.kind, &source_key)?;
        let target_id = identity
            .map(|i| i.target_id)
            .or_else(|| {
                prior
                    .filter(|v| v.source_key == source_key)
                    .map(|v| v.target_id.clone())
            })
            .unwrap_or_else(|| repo.import_id());
        values["row_id"] = json!(id);
        let row = Row {
            id,
            batch_id: b.id.clone(),
            school_id: b.school_id.clone(),
            kind: q.kind,
            source: Source {
                file_id: file.file_id.clone(),
                revision_id: file.id.clone(),
                row: line.row,
                sheet: parsed.sheet.clone(),
            },
            raw,
            values,
            target_id,
            source_key,
            effective_mode: b.default_on_existing,
            input_digest: String::new(),
            operation_id: repo.import_id(),
            dependencies: vec![],
            target_decision: None,
            reference_selections: None,
            resolved_references: None,
            collection: None,
            current: None,
            proposed: None,
            expected_digest: None,
            outcome: if issues.is_empty() {
                Outcome::Pending
            } else {
                Outcome::Blocked
            },
            issues,
            result: None,
        };
        repo.save_identity(&row, false)?;
        rows.push(row);
    }
    for mut row in old {
        if row.source.file_id == file.file_id && !seen.contains(&row.id) && !row.outcome.done() {
            row.outcome = Outcome::Cancelled;
            rows.push(row)
        }
    }
    repo.insert_file(&file)?;
    repo.save_rows(&rows, at)?;
    b.invalidate(at);
    repo.save_batch(&b)?;
    Ok(file)
}
pub fn cancel(repo: &impl Imports, a: &Actor, id: &str, at: Instant) -> Result<Batch> {
    let mut b = batch(repo, a, id, true)?;
    b.state = State::Cancelled;
    b.updated_at = at;
    let mut rows = repo.import_rows(id)?;
    rows.retain(|r| matches!(r.outcome, Outcome::Pending | Outcome::Failed));
    for row in &mut rows {
        row.outcome = Outcome::Cancelled
    }
    repo.save_rows(&rows, at)?;
    repo.save_batch(&b)?;
    Ok(b)
}
fn counts(rows: &[Row]) -> Counts {
    let mut counts = Counts::new();
    for r in rows {
        *counts
            .entry(text(&json!(r.outcome)).to_owned())
            .or_default() += 1;
        if let Some(Value::Object(result)) = &r.result {
            for (k, v) in result {
                if let Some(n) = v.as_u64() {
                    *counts.entry(k.clone()).or_default() += n as u32
                }
            }
        }
    }
    counts
}
pub fn detail(repo: &impl Imports, a: &Actor, id: &str) -> Result<Detail> {
    let b = batch(repo, a, id, false)?;
    let files = repo.import_files(id)?;
    for f in &files {
        auth::read(a, f.kind.name())?
    }
    let rows = repo.import_rows(id)?;
    let mut facts = Facts::new(repo, &b);
    for row in &rows {
        if facts.get(row.kind.name(), &row.target_id)?.is_none() {
            if !auth::owns(a, &b) {
                return Err(Error::Forbidden);
            }
            auth::write(a, row.kind)?;
        } else {
            for links in row.resolved_references.iter() {
                for key in links.keys() {
                    let parts: Value = serde_json::from_str(key).map_err(|_| Error::Storage)?;
                    auth::read(a, text(&parts[0]))?;
                }
            }
        }
    }
    Ok(Detail {
        batch: b,
        files,
        counts: counts(&rows),
        rows,
    })
}
pub fn history(
    repo: &impl Imports,
    a: &Actor,
    before: Option<&str>,
    limit: u32,
) -> Result<Vec<Batch>> {
    auth::session(a)?;
    let mut batches = vec![];
    for b in repo.import_history(before, limit)? {
        match detail(repo, a, &b.id) {
            Ok(_) => batches.push(b),
            Err(Error::Forbidden) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(batches)
}
