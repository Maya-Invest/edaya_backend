use super::*;

fn snapshot(rows: &[Row]) -> Value {
    Value::Array(
        rows.iter()
            .map(|r| {
                json!([
                    r.id,
                    r.input_digest,
                    r.expected_digest,
                    r.proposed,
                    r.effective_mode,
                    r.outcome,
                    r.dependencies,
                    r.resolved_references,
                    r.collection,
                    r.target_id,
                    r.issues
                ])
            })
            .collect(),
    )
}
pub fn validate(
    repo: &impl Imports,
    a: &Actor,
    id: &str,
    retry: bool,
    at: Instant,
) -> Result<Detail> {
    let mut b = batch(repo, a, id, true)?;
    // Retry invalidates the approval. Never detach an in-flight worker from it.
    b.mutable()?;
    if retry {
        b.invalidate(at)
    }
    let rows = review(repo, a, &b, at)?;
    let proposed: Vec<_> = rows.iter().filter(|r| r.proposed.is_some()).collect();
    repo.reserve_identities(&proposed)?;
    b.revision += 1;
    b.state = State::Validated;
    b.work_id = None;
    b.approval = None;
    b.updated_at = at;
    b.preview_digest =
        Some(repo.fingerprint(&json!([b.revision, b.default_on_existing, snapshot(&rows)]))?);
    repo.save_rows(&rows, at)?;
    repo.save_batch(&b)?;
    detail(repo, a, id)
}
pub fn confirm(
    repo: &impl Imports,
    s: &Session,
    id: &str,
    rev: u32,
    digest: &str,
    at: Instant,
) -> Result<Batch> {
    let a = &s.actor;
    let mut b = batch(repo, a, id, true)?;
    let stale = violation("IMPORT_PREVIEW_STALE");
    if let Some(previous) = repo.approved_preview(id, rev)? {
        return if previous == digest {
            Ok(b)
        } else {
            Err(stale)
        };
    }
    if b.state != State::Validated
        || b.revision != rev
        || b.preview_digest.as_deref() != Some(digest)
    {
        return Err(stale);
    }
    if repo
        .import_files(id)?
        .iter()
        .any(|f| f.template_version != f.kind.template().version)
    {
        return Err(violation("IMPORT_TEMPLATE_OBSOLETE"));
    }
    let rows = review(repo, a, &b, at)?;
    if repo.fingerprint(&json!([rev, b.default_on_existing, snapshot(&rows)]))? != digest {
        return Err(stale);
    }
    if !rows.iter().any(|r| r.outcome == Outcome::Pending) {
        return Err(violation("IMPORT_NO_READY_ROWS"));
    }
    for r in rows.iter().filter(|r| r.outcome == Outcome::Pending) {
        auth::write(a, r.kind)?
    }
    b.approval = Some(Approval {
        staff_member_id: a.profile().actor_id.clone(),
        subject_id: a.profile().subject_id.clone(),
        assurance_level: s.assurance,
        authenticated_at: at,
        approved_at: at,
        revision: rev,
        preview_digest: digest.to_owned(),
    });
    b.work_id = Some(repo.import_id());
    b.state = State::Running;
    b.updated_at = at;
    repo.save_approval(&b)?;
    repo.save_batch(&b)?;
    Ok(b)
}
