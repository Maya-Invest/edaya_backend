use super::*;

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
    // Only the latest revision of each file is live. Restoring earlier bytes
    // is a new revision, while replaying the current upload is a no-op.
    let mut seen_files = HashSet::new();
    let current: Vec<_> = files
        .iter()
        .rev()
        .filter(|f| seen_files.insert(&f.file_id))
        .collect();
    if let Some(file) = current.iter().copied().find(|f| {
        f.sha256 == sha && f.kind == q.kind && q.file_id.as_ref().is_none_or(|id| id == &f.file_id)
    }) {
        return Ok(file.clone());
    }
    let (file_id, revision) = if let Some(id) = q.file_id {
        let prior = current
            .iter()
            .find(|f| f.file_id == id && f.kind == q.kind)
            .ok_or(violation("IMPORT_FILE_REFERENCE_INVALID"))?;
        (id, prior.revision + 1)
    } else {
        (repo.import_id(), 1)
    };
    let remaining: Vec<_> = current
        .into_iter()
        .filter(|f| f.file_id != file_id)
        .map(|f| f.id.as_str())
        .collect();
    if repo.import_row_count(&b.id, &remaining)? + parsed.rows.len() > 10_000 {
        return Err(violation("IMPORT_BATCH_ROW_LIMIT"));
    }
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
    let old = if revision == 1 {
        Vec::new()
    } else {
        repo.import_file_rows(&b.id, &file.file_id)?
    };
    let previous: HashMap<_, _> = old
        .iter()
        .filter(|r| r.source.file_id == file.file_id)
        .map(|r| (r.id.as_str(), r))
        .collect();
    let mut seen = HashSet::new();
    let mut rows = Vec::with_capacity(parsed.rows.len());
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
        let target_id = prior
            .filter(|v| v.source_key == source_key)
            .map(|v| v.target_id.clone())
            .unwrap_or_default();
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
        rows.push(row);
    }
    // The first occurrence of a source reserves its target for later lines
    // in this upload, including identical sources in different SQL chunks.
    let keys: Vec<_> = rows.iter().map(|r| r.source_key.as_str()).collect();
    let mut identities = repo.import_identities(q.kind, &keys)?;
    for row in &mut rows {
        let identity = identities
            .entry(row.source_key.clone())
            .or_insert_with(|| Identity {
                target_id: if row.target_id.is_empty() {
                    repo.import_id()
                } else {
                    row.target_id.clone()
                },
                bound: false,
            });
        row.target_id.clone_from(&identity.target_id);
    }
    repo.reserve_identities(&rows.iter().collect::<Vec<_>>())?;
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
    if matches!(b.state, State::Completed | State::Cancelled) {
        return Ok(b);
    }
    b.state = State::Cancelled;
    b.work_id = None;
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
