use super::*;

fn grant_session(repo: &impl Imports, b: &Batch, at: Instant) -> Result<Session> {
    let consent = b
        .approval
        .as_ref()
        .filter(|v| {
            v.revision == b.revision && Some(&v.preview_digest) == b.preview_digest.as_ref()
        })
        .ok_or(Error::Forbidden)?;
    let principal = Principal {
        subject: consent.subject_id.clone(),
        assurance: consent.assurance_level,
        teacher_scope: None,
    };
    let s = crate::services::current_session(
        repo,
        &b.school_id,
        &principal,
        crate::services::Selection {
            kind: Some(Kind::Staff),
            actor_id: Some(consent.staff_member_id.clone()),
            year: Some(b.academic_year_id.clone()),
        },
        at,
    )?;
    auth::owner(&s.actor, b)?;
    Ok(s)
}
fn run(
    repo: &impl Imports,
    b: &Batch,
    group: &mut [Row],
    issuer: &Issuer<'_>,
    at: Instant,
) -> Result<()> {
    let session = grant_session(repo, b, at)?;
    let a = &session.actor;
    let mut facts = Facts::for_execution(repo, b, group)?;
    let mut prepared = Vec::new();
    for r in group.iter() {
        if r.outcome.done() {
            continue;
        }
        let mut row = r.clone();
        row.resolved_references = Some(Links::new());
        row.dependencies.clear();
        let identity = repo.import_identity(row.kind, &row.source_key)?;
        facts
            .prepare(a, &mut row, identity.as_ref(), at)
            .map_err(|e| {
                if e.code == "IMPORT_TRANSIENT_FAILURE" {
                    Error::Storage
                } else if e.code == "IMPORT_ACCESS_DENIED" {
                    Error::Forbidden
                } else {
                    violation("IMPORT_TARGET_CHANGED")
                }
            })?;
        let generated =
            r.kind == ClassOfferings && r.current.is_none() && !r.dependencies.is_empty();
        let mut proposal = r.proposed.clone();
        if let (Some(old), Some(new)) = (&mut proposal, &row.proposed)
            && r.kind == TeacherAssignments
            && text(&old["classSubjectId"]).starts_with("pending:")
        {
            old["classSubjectId"] = new["classSubjectId"].clone();
        }
        if r.resolved_references != row.resolved_references
            || (!generated
                && (r.expected_digest != row.expected_digest
                    || r.target_id != row.target_id
                    || proposal != row.proposed))
        {
            return Err(violation("IMPORT_TARGET_CHANGED"));
        }
        prepared.push(row)
    }
    if let Some(collection) = group.first().and_then(|r| r.collection.as_ref()) {
        let before: Vec<_> = facts
            .all("guardianLinks")?
            .values()
            .filter(|l| l["guardianId"] == collection.owner_id)
            .cloned()
            .collect();
        if collection.before != before {
            return Err(violation("IMPORT_TARGET_CHANGED"));
        }
        a.manage_guardian()?;
        for link in &before {
            if !group.iter().any(|r| {
                r.proposed
                    .as_ref()
                    .is_some_and(|v| v["studentId"] == link["studentId"])
            }) {
                repo.remove_import_link(&collection.owner_id, text(&link["id"]))?
            }
        }
    }
    for (r, prepared) in group.iter_mut().filter(|r| !r.outcome.done()).zip(prepared) {
        let unchanged = prepared.current.is_some() && prepared.current == prepared.proposed;
        let skip = prepared.current.is_some() && r.effective_mode == Mode::S;
        let result = if unchanged || skip {
            json!({"targetId":prepared.target_id})
        } else {
            apply(repo, a, b, &prepared, issuer, at)?
        };
        r.target_id = prepared.target_id;
        r.result = Some(result);
        r.outcome = if prepared.current.is_none() {
            Outcome::Created
        } else if skip || unchanged && matches!(r.kind, Billing | Payments) {
            Outcome::Skipped
        } else if unchanged && r.collection.is_none() {
            Outcome::Unchanged
        } else {
            Outcome::Updated
        };
        repo.bind_identity(r)?;
        repo.save_outcome(r)?;
    }
    repo.save_rows(group, at)
}
/// A failure is recorded in a separate transaction, after all row effects roll back.
pub struct Attempt {
    batch: String,
    revision: u32,
    operations: Vec<(String, String)>,
    issue: Issue,
}
pub fn failed(repo: &impl Imports, attempt: Attempt, at: Instant) -> Result<()> {
    let Some(b) = repo.import_batch(&attempt.batch)? else {
        return Ok(());
    };
    if b.revision != attempt.revision || b.state != State::Running {
        return Ok(());
    }
    let mut rows = Vec::new();
    for (id, operation) in attempt.operations {
        if let Some(mut row) = repo.import_row(&b.id, &id)?
            && row.outcome == Outcome::Pending
            && row.operation_id == operation
        {
            row.block(attempt.issue.clone());
            rows.push(row);
        }
    }
    repo.save_rows(&rows, at)
}

// Keep a complete guardian replacement atomic, even when some members already
// have receipts. All other work units consist of a single row.
fn members(repo: &impl Imports, first: Row) -> Result<Vec<Row>> {
    let Some(collection) = &first.collection else {
        return Ok(vec![first]);
    };
    let mut rows = Vec::with_capacity(collection.member_ids.len());
    for id in &collection.member_ids {
        rows.push(
            repo.import_row(&first.batch_id, id)?
                .ok_or(Error::Storage)?,
        );
    }
    Ok(rows)
}

fn over_capacity(repo: &impl Imports, b: &Batch, r: &Row) -> Result<bool> {
    if r.kind != Students {
        return Ok(false);
    }
    let Some(class) = r.proposed.as_ref().and_then(|v| v["classGroupId"].as_str()) else {
        return Ok(false);
    };
    if r.current
        .as_ref()
        .is_some_and(|v| v["classGroupId"] == class || r.effective_mode == Mode::S)
    {
        return Ok(false);
    }
    Ok(repo
        .import_class_load(&b.id, &b.academic_year_id, class)?
        .is_some_and(|(limit, requested)| requested > limit))
}

pub fn advance(
    repo: &impl Imports,
    issuer: &Issuer<'_>,
    at: Instant,
    mark: impl FnOnce(Attempt),
) -> Result<bool> {
    let Some(mut b) = repo.import_running()? else {
        return Ok(false);
    };
    let Some(mut first) = repo.import_heads(&b.id)?.into_iter().min_by(|a, b| {
        a.kind
            .template()
            .rank
            .cmp(&b.kind.template().rank)
            .then(a.id.cmp(&b.id))
    }) else {
        b.state = State::Completed;
        b.work_id = None;
        b.updated_at = at;
        repo.save_batch(&b)?;
        return Ok(true);
    };
    // Dependencies normally precede their consumers by template rank. Follow
    // any remaining pending predecessor without materializing unrelated rows.
    let mut visited = HashSet::new();
    let mut group = 'work: loop {
        if over_capacity(repo, &b, &first)? {
            // The roster changed after approval. Recheck the whole cohort so
            // everyone competing for the remaining seats is blocked together.
            let mut rows = repo.import_rows(&b.id)?;
            rows.retain(|r| r.outcome == Outcome::Pending && r.kind == Students);
            preview::capacity(&mut Facts::new(repo, &b), &mut rows)?;
            rows.retain(|r| r.outcome == Outcome::Blocked);
            if rows.is_empty() {
                return Err(Error::Storage);
            }
            repo.save_rows(&rows, at)?;
            return Ok(true);
        }
        visited.insert(first.id.clone());
        let mut group = members(repo, first)?;
        for id in group.iter().flat_map(|r| &r.dependencies) {
            match repo.import_row(&b.id, id)? {
                Some(dep) if dep.outcome.done() => continue,
                Some(dep) if dep.outcome == Outcome::Pending && !visited.contains(id) => {
                    first = dep;
                    continue 'work;
                }
                _ => {
                    group.retain(|r| r.outcome == Outcome::Pending);
                    for row in &mut group {
                        row.block(Issue::error("IMPORT_DEPENDENCY_BLOCKED"));
                    }
                    repo.save_rows(&group, at)?;
                    return Ok(true);
                }
            }
        }
        break group;
    };
    if let Err(e) = run(repo, &b, &mut group, issuer, at) {
        if e != Error::Storage {
            mark(Attempt {
                batch: b.id,
                revision: b.revision,
                operations: group
                    .iter()
                    .map(|r| (r.id.clone(), r.operation_id.clone()))
                    .collect(),
                issue: Issue::from(e.clone()),
            });
        }
        return Err(e);
    }
    Ok(true)
}
