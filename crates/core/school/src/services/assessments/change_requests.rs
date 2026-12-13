use super::*;

fn correction(repo: &impl Assessments, p: &Profile, id: &str) -> Result<Correction> {
    repo.grade_correction(id)?
        .filter(|c| c.school_id == p.school_id)
        .ok_or(Error::Forbidden)
}
fn replay(repo: &impl Assessments, p: &Profile, key: Command<'_>) -> Result<Option<Correction>> {
    repo.grade_replay(p, key)?
        .map(|ids| correction(repo, p, ids.first().ok_or(Error::Storage)?))
        .transpose()
}
pub fn request(
    repo: &impl Assessments,
    actor: &Actor,
    mut cmd: Request,
    revise: bool,
    now: Instant,
) -> Result<Correction> {
    cmd.clean(revise)?;
    let p = actor.profile();
    let key = Command::Request(&cmd);
    let (sheet, c) = load(repo, actor, &cmd.assessment_id, &[EDIT])?;
    let prior = if let Some(id) = &cmd.correction_id {
        let old = correction(repo, p, id)?;
        if old.author_subject_id != p.subject_id || old.assessment_id != sheet.id {
            return Err(Error::Forbidden);
        }
        Some(old)
    } else {
        None
    };
    if let Some(row) = replay(repo, p, key)? {
        return Ok(row);
    }
    if let Some(old) = &prior {
        old.pending(cmd.expected_version.ok_or(Error::Forbidden)?)?
    }
    if sheet.marks_status != Stage::Submitted {
        return Err(conflict(
            "MARKS_NOT_SUBMITTED",
            "Submit the marks before requesting a correction",
        ));
    }
    sheet.revision(cmd.expected_revision)?;
    let grading = check_policy(cmd.expected_grading_revision, c.policy.as_ref())?;
    let ids = std::slice::from_ref(&sheet.id);
    let existing = repo.grade_corrections(ids)?;
    let marks = repo.assessment_results(ids)?;
    let mut seen = HashSet::new();
    let mut changes = vec![];
    for change in &cmd.changes {
        if !seen.insert(&change.result_id) {
            return Err(conflict(
                "DUPLICATE_ASSESSMENT_MARK",
                "Each mark may appear only once in a correction",
            ));
        }
        if existing.iter().any(|other| {
            other.status == "pending"
                && Some(&other.id) != cmd.correction_id.as_ref()
                && other
                    .changes
                    .iter()
                    .any(|m| m.result_id == change.result_id)
        }) {
            return Err(conflict(
                "MARKS_CORRECTION_PENDING",
                "A selected student already has a pending correction",
            ));
        }
        let row = marks
            .iter()
            .find(|m| {
                m.id == change.result_id
                    && sheet
                        .marks_review
                        .roster_student_ids
                        .contains(&m.student_id)
            })
            .ok_or(Error::Forbidden)?;
        unlocked(repo, &sheet, &row.student_id)?;
        let proposed = row.propose(&change.proposed, &sheet, c.policy.as_ref())?;
        changes.push(Change {
            result_id: row.id.clone(),
            student_id: row.student_id.clone(),
            revision: row.revision,
            before: row.values(),
            proposed: proposed.values(),
        })
    }
    let row = if let Some(mut old) = prior {
        old.revise(
            cmd.reason.clone(),
            changes,
            sheet.marks_revision,
            grading,
            now,
        )?;
        old
    } else {
        Correction {
            id: repo.generate_id(),
            school_id: p.school_id.clone(),
            assessment_id: sheet.id,
            status: "pending".into(),
            version: 0,
            base_revision: sheet.marks_revision,
            base_grading_revision: grading,
            author_subject_id: p.subject_id.clone(),
            reason: cmd.reason.clone(),
            changes,
            created_at: now,
            revisions: vec![],
            decided_at: None,
            decided_by: None,
            rejection_reason: None,
        }
    };
    repo.store_grade_correction(&row)?;
    repo.grade_commit(p, key, std::slice::from_ref(&row.id), now)?;
    Ok(row)
}
pub fn decide(
    repo: &impl Assessments,
    actor: &Actor,
    mut cmd: Decide,
    action: Action,
    now: Instant,
) -> Result<Correction> {
    request_id(&mut cmd.request_id)?;
    cmd.reason = cmd.reason.as_deref().map(required).transpose()?;
    if (action == Action::Reject) != cmd.reason.is_some() {
        return Err(Error::Invalid("Invalid decision reason"));
    }
    let p = actor.profile();
    let mut row = correction(repo, p, &cmd.correction_id)?;
    let withdraw = action == Action::Withdraw;
    let (mut sheet, c) = load(
        repo,
        actor,
        &row.assessment_id,
        &[if withdraw { EDIT } else { VALIDATE }],
    )?;
    if withdraw {
        if row.author_subject_id != p.subject_id {
            return Err(Error::Forbidden);
        }
    } else {
        actor.require_staff(&row.school_id)?;
        if !actor.class_access(VALIDATE, &c.class) {
            return Err(Error::Forbidden);
        }
        if row.author_subject_id == p.subject_id {
            return Err(conflict(
                "MARKS_SELF_APPROVAL",
                "The correction author cannot review their own request",
            ));
        }
    }
    let key = Command::Decide(action, &cmd);
    if let Some(existing) = replay(repo, p, key)? {
        return Ok(existing);
    }
    row.pending(cmd.expected_version)?;
    if action == Action::Approve {
        if sheet.marks_status != Stage::Submitted {
            return Err(conflict(
                "MARKS_NOT_SUBMITTED",
                "The evaluation must remain submitted",
            ));
        }
        check_policy(Some(row.base_grading_revision), c.policy.as_ref())?;
        let mut results = repo.assessment_results(std::slice::from_ref(&sheet.id))?;
        for change in &row.changes {
            unlocked(repo, &sheet, &change.student_id)?;
            let mark = results
                .iter_mut()
                .find(|r| r.id == change.result_id)
                .ok_or_else(|| conflict("MARKS_REVISION_CONFLICT", "A source mark changed"))?;
            mark.approve(change, &sheet, c.policy.as_ref())?;
            repo.store_result(mark)?;
        }
        sheet.advance(1)?;
        save(repo, &sheet, &c)?;
    }
    row.decide(action, p.subject_id.clone(), cmd.reason.clone(), now)?;
    repo.store_grade_correction(&row)?;
    repo.grade_commit(p, key, std::slice::from_ref(&row.id), now)?;
    Ok(row)
}
