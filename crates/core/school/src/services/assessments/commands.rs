use super::*;

fn persist(
    repo: &impl Assessments,
    actor: &Actor,
    row: Sheet,
    old: Option<&Sheet>,
    now: Instant,
) -> Result<Sheet> {
    let context = Context::authorize(repo, actor, &row, &[WRITE])?;
    let when = date(repo, &row)?;
    let changed = old.is_some_and(|prev| {
        prev.class_subject_id != row.class_subject_id
            || prev.lesson_session_id != row.lesson_session_id
            || prev.due_at != row.due_at
            || prev.starts_at != row.starts_at
    });
    if !context.offer.is_offered && (old.is_none() || changed && when >= now) {
        return Err(conflict(
            "CLASS_SUBJECT_NOT_OFFERED",
            "This class subject is not offered and cannot be assessed",
        ));
    }
    if row.starts_at.is_some()
        && repo.school_info()?.enforce_schedule_conflicts
        && repo.conflict_in_class(&row)?
    {
        return Err(conflict(
            "SCHEDULE_CONFLICT",
            "The class already has a scheduled occurrence",
        ));
    }
    let mut stored = row.clone();
    if let Some(old) = old {
        let results = repo.assessment_results(std::slice::from_ref(&row.id))?;
        if changed && !results.is_empty() {
            let eligible = roster(repo, &row)?;
            if results.iter().any(|m| !eligible.contains(&m.student_id)) {
                return Err(conflict(
                    "SUBJECT_ENROLLMENT_HISTORY_CONFLICT",
                    "The new occurrence date or subject would contradict saved marks or attendance",
                ));
            }
            if old.class_subject_id != row.class_subject_id {
                return Err(conflict(
                    "ASSESSMENT_RESULTS_ALREADY_RECORDED",
                    "This assessment already has marks",
                ));
            }
        }
        if results
            .iter()
            .any(|m| m.score.is_some_and(|s| s > row.max_score))
        {
            return Err(conflict(
                "SCORE_EXCEEDS_MAX_SCORE",
                "The maximum score would invalidate recorded marks",
            ));
        }
        // The entity save hook updates the stored sheet after assembling the command response.
        stored.advance(1)?;
    }
    save(repo, &stored, &context)?;
    Ok(row)
}
pub fn create(
    repo: &impl Assessments,
    actor: &Actor,
    input: Create,
    now: Instant,
) -> Result<Sheet> {
    let row = input.build(now)?;
    if let Some(existing) = repo.assessment(&row.id)? {
        Context::authorize(repo, actor, &existing, &[WRITE])?;
        let mut retry = row.clone();
        retry.created_at = existing.created_at;
        if retry == existing {
            return Ok(existing);
        }
        return Err(conflict(
            "MARKS_STATE_COMMAND_REQUIRED",
            "Marks review state is managed by review commands",
        ));
    }
    persist(repo, actor, row, None, now)
}
pub fn update(
    repo: &impl Assessments,
    actor: &Actor,
    input: Update,
    now: Instant,
) -> Result<Sheet> {
    let (before, _) = load(repo, actor, &input.assessment_id, &[WRITE])?;
    let mut sheet = before.clone();
    sheet.update(input)?;
    persist(repo, actor, sheet, Some(&before), now)
}
pub fn complete(
    repo: &impl Assessments,
    actor: &Actor,
    input: Complete,
    now: Instant,
) -> Result<Sheet> {
    let (before, _) = load(repo, actor, &input.assessment_id, &[WRITE])?;
    before.draft()?;
    let mut sheet = before.clone();
    sheet.completed_at = Some(input.completed_at.unwrap_or(now));
    persist(repo, actor, sheet, Some(&before), now)
}
pub fn remove(repo: &impl Assessments, actor: &Actor, id: &str) -> Result<()> {
    actor.require_staff(&actor.profile().school_id)?;
    let (sheet, _) = load(repo, actor, id, &[WRITE])?;
    sheet.draft()?;
    if !sheet.marks_review.history.is_empty() {
        return Err(conflict(
            "ASSESSMENT_REVIEW_HISTORY_RETAINED",
            "An evaluation with marks review history cannot be deleted",
        ));
    }
    if !repo
        .assessment_results(std::slice::from_ref(&sheet.id))?
        .is_empty()
    {
        return Err(conflict(
            "ASSESSMENT_HAS_MARKS",
            "Delete draft marks before deleting an evaluation",
        ));
    }
    repo.delete_assessment(&sheet.id)
}
pub fn single(
    repo: &impl Assessments,
    actor: &Actor,
    mut cmd: Single,
    compliance: bool,
    now: Instant,
) -> Result<Mark> {
    request_id(&mut cmd.request_id)?;
    cmd.id = required(&cmd.id)?;
    let batch = Batch {
        request_id: cmd.request_id.clone(),
        assessment_id: cmd.assessment_id.clone(),
        expected_revision: cmd.expected_revision,
        expected_grading_revision: cmd.expected_grading_revision,
        results: vec![Input {
            id: cmd.id.clone(),
            student_id: cmd.student_id.clone(),
            score: cmd.score,
            designation: cmd.designation,
            notes: cmd.notes.clone(),
            status: cmd.status,
        }],
    };
    write(repo, actor, &batch, Command::Single(&cmd, compliance), now)?
        .pop()
        .ok_or(Error::Storage)
}
pub fn record(
    repo: &impl Assessments,
    actor: &Actor,
    mut cmd: Batch,
    now: Instant,
) -> Result<Vec<Mark>> {
    request_id(&mut cmd.request_id)?;
    if !(1..=500).contains(&cmd.results.len()) {
        return Err(conflict(
            "MARK_BATCH_SIZE_INVALID",
            "A marks batch must contain 1–500 rows",
        ));
    }
    for input in &mut cmd.results {
        input.id = required(&input.id)?;
        input.notes = input.notes.as_deref().map(required).transpose()?
    }
    write(repo, actor, &cmd, Command::Batch(&cmd), now)
}

fn write(
    repo: &impl Assessments,
    actor: &Actor,
    cmd: &Batch,
    key: Command<'_>,
    now: Instant,
) -> Result<Vec<Mark>> {
    let p = actor.profile();
    let (mut sheet, c) = load(repo, actor, &cmd.assessment_id, &[EDIT])?;
    if let Some(ids) = repo.grade_replay(p, key)? {
        let mut rows = repo.results_by_id(&ids)?;
        return ids
            .iter()
            .map(|id| {
                rows.iter()
                    .position(|r| &r.id == id && r.assessment_id == sheet.id)
                    .map(|i| rows.swap_remove(i))
                    .ok_or(Error::Forbidden)
            })
            .collect();
    }
    sheet.revision(cmd.expected_revision)?;
    sheet.draft()?;
    check_policy(cmd.expected_grading_revision, c.policy.as_ref())?;
    let eligible = roster(repo, &sheet)?;
    let ids = cmd.results.iter().map(|v| v.id.clone()).collect::<Vec<_>>();
    let previous = repo.results_by_id(&ids)?;
    let existing = repo.assessment_results(std::slice::from_ref(&sheet.id))?;
    let mut students = HashSet::new();
    let mut unique = HashSet::new();
    let mut out = vec![];
    for input in &cmd.results {
        let prior = previous.iter().find(|m| m.id == input.id);
        if let Some(old) = prior {
            if old.assessment_id != sheet.id || old.student_id != input.student_id {
                return Err(conflict(
                    "MARK_TARGET_IMMUTABLE",
                    "A mark cannot be reassigned to another student or evaluation",
                ));
            }
        } else if !eligible.contains(&input.student_id) {
            return Err(conflict(
                "ACTIVE_ENROLLMENT_REQUIRED",
                "The student does not participate in the subject on the assessment date",
            ));
        }
        if !students.insert(&input.student_id)
            || !unique.insert(&input.id)
            || existing
                .iter()
                .any(|m| m.student_id == input.student_id && m.id != input.id)
        {
            return Err(conflict(
                "DUPLICATE_ASSESSMENT_MARK",
                "A student can have only one mark per evaluation",
            ));
        }
        unlocked(repo, &sheet, &input.student_id)?;
        let compliance = matches!(key, Command::Single(_, true));
        let (score, designation) = if compliance {
            (
                prior.and_then(|r| r.score),
                prior.and_then(|r| r.designation),
            )
        } else {
            (
                input.score,
                input
                    .designation
                    .or(input.score.map(|_| Designation::Scored)),
            )
        };
        let mut row = Mark {
            id: input.id.clone(),
            student_id: input.student_id.clone(),
            assessment_id: sheet.id.clone(),
            revision: prior.map_or(0, |m| m.revision),
            created_at: prior.map_or(now, |m| m.created_at),
            created_by: None,
            score,
            designation,
            status: if compliance {
                input.status
            } else {
                prior.and_then(|m| m.status).or(input.status)
            },
            notes: if compliance {
                input.notes.clone()
            } else {
                prior
                    .and_then(|m| m.notes.clone())
                    .or_else(|| input.notes.clone())
            },
            original_entry: prior.and_then(|m| m.original_entry.clone()),
            calculation: prior.and_then(|m| m.calculation.clone()),
        };
        row.notes = row.notes.as_deref().map(required).transpose()?;
        if prior.is_none_or(|m| m.score != score || m.designation != designation) {
            row.capture(&sheet, c.policy.as_ref())?;
            sheet.edited(&p.subject_id, &row.id)
        }
        out.push(row)
    }
    for row in &out {
        repo.store_result(row)?
    }
    sheet.advance(out.len() as u32)?;
    save(repo, &sheet, &c)?;
    repo.grade_commit(p, key, &ids, now)?;
    Ok(out)
}
pub fn submit(
    repo: &impl Assessments,
    actor: &Actor,
    mut cmd: Submit,
    now: Instant,
) -> Result<Sheet> {
    request_id(&mut cmd.request_id)?;
    let p = actor.profile();
    let key = Command::Submit(&cmd);
    let (mut row, c) = load(repo, actor, &cmd.assessment_id, &[EDIT])?;
    if repo.grade_replay(p, key)?.is_some() {
        return Ok(row);
    }
    row.revision(cmd.expected_revision)?;
    let mut results = repo.assessment_results(std::slice::from_ref(&row.id))?;
    let ids = roster(repo, &row)?;
    row.submit(&p.subject_id, ids, &results, now)?;
    for result in &mut results {
        result.advance()?;
        repo.store_result(result)?
    }
    save(repo, &row, &c)?;
    repo.grade_commit(p, key, std::slice::from_ref(&row.id), now)?;
    Ok(row)
}
