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
    let mut facts = Facts::new(repo, b);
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
    operations: Vec<String>,
    issue: Issue,
}
pub fn failed(repo: &impl Imports, attempt: Attempt, at: Instant) -> Result<()> {
    let Some(b) = repo.import_batch(&attempt.batch)? else {
        return Ok(());
    };
    if b.revision != attempt.revision || b.state != State::Running {
        return Ok(());
    }
    let mut rows = repo.import_rows(&b.id)?;
    rows.retain(|r| r.outcome == Outcome::Pending && attempt.operations.contains(&r.operation_id));
    for row in &mut rows {
        row.block(attempt.issue.clone())
    }
    repo.save_rows(&rows, at)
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
    let mut rows = repo.import_rows(&b.id)?;
    rows.sort_by_key(|r| r.kind.template().rank);
    let before: HashMap<_, _> = rows.iter().map(|r| (r.id.clone(), r.outcome)).collect();
    let mut facts = Facts::new(repo, &b);
    preview::capacity(&mut facts, &mut rows)?;
    let mut changed = vec![];
    for r in &mut rows {
        if r.outcome == Outcome::Pending
            && r.dependencies
                .iter()
                .any(|id| before.get(id).is_none_or(|s| s.stopped()))
        {
            r.block(Issue::error("IMPORT_DEPENDENCY_BLOCKED"))
        }
        if r.outcome != before[&r.id] {
            changed.push(r.clone())
        }
    }
    if !changed.is_empty() {
        repo.save_rows(&changed, at)?;
        return Ok(true);
    }
    let pending = rows.iter().filter(|r| r.outcome == Outcome::Pending);
    if pending.clone().next().is_none() {
        b.state = State::Completed;
        b.work_id = None;
        b.updated_at = at;
        repo.save_batch(&b)?;
        return Ok(true);
    }
    for r in pending {
        let group: Vec<_> = if let Some(c) = &r.collection {
            rows.iter()
                .filter(|m| c.member_ids.contains(&m.id))
                .collect()
        } else {
            vec![r]
        };
        if group.iter().any(|g| {
            g.dependencies
                .iter()
                .any(|id| before.get(id).is_none_or(|s| !s.done()))
        }) {
            continue;
        }
        let mut group = group.into_iter().cloned().collect::<Vec<_>>();
        if let Err(e) = run(repo, &b, &mut group, issuer, at) {
            if e != Error::Storage {
                mark(Attempt {
                    batch: b.id,
                    revision: b.revision,
                    operations: group.iter().map(|r| r.operation_id.clone()).collect(),
                    issue: Issue::from(e.clone()),
                });
            }
            return Err(e);
        }
        return Ok(true);
    }
    for row in rows.iter_mut().filter(|r| r.outcome == Outcome::Pending) {
        row.block(Issue::error("IMPORT_DEPENDENCY_BLOCKED"))
    }
    repo.save_rows(&rows, at)?;
    Ok(true)
}
