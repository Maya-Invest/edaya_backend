use super::*;

pub(crate) fn invalidate(
    repo: &impl Selections,
    class: &Class,
    offering: &OfferingId,
    old: Option<&Participation>,
    next: Option<&Participation>,
    now: Instant,
) -> Result<()> {
    let changed = |at| {
        old.is_some_and(|row| row.effective_at(at)) != next.is_some_and(|row| row.effective_at(at))
    };
    for (id, at) in repo.draft_times(offering)? {
        if changed(at) {
            repo.invalidate_draft(&id)?;
        }
    }
    let scope = LessonScope {
        classes: vec![],
        subjects: vec![offering.clone()],
        lessons: vec![],
    };
    for lesson in repo
        .sessions(&scope, None)?
        .into_iter()
        .filter(|l| changed(l.starts_at))
    {
        if lesson.class_group_id != class.id || lesson.school_id != class.school_id {
            return Err(Error::Storage);
        }
        let occ = attendance::Occurrence::Lesson {
            lesson_session_id: lesson.id.clone(),
        };
        let mut sheet = match repo.sheet(&occ.key()?)? {
            Some(row) if row.submitted() => continue,
            Some(row) => row,
            None => attendance::Sheet::fresh(class, &occ, lesson.starts_at, now)?,
        };
        sheet.version = sheet.version.checked_add(1).ok_or(Error::Storage)?;
        repo.save_session(&lesson, Some(&sheet))?;
    }
    Ok(())
}
pub(super) fn subject<'a>(
    program: &'a Program,
    class: &Class,
    id: &OfferingId,
) -> Result<(&'a ClassSubject, &'a teaching::Subject)> {
    let offering = program
        .offerings
        .iter()
        .find(|o| o.class_group_id == class.id && o.id == *id)
        .ok_or(Error::Forbidden)?;
    let subject = program
        .subjects
        .iter()
        .find(|s| {
            s.id == offering.subject_id
                && s.school_id == class.school_id
                && s.grade_level_id == class.grade_level_id
                && s.academic_year_id == class.academic_year_id
        })
        .ok_or(Error::Forbidden)?;
    Ok((offering, subject))
}
pub fn manage(
    repo: &impl Selections,
    actor: &Actor,
    mut cmd: Manage,
    now: Instant,
) -> Result<Outcome> {
    cmd.clean()?;
    let profile = actor.profile();
    actor.require_staff(&profile.school_id)?;
    let school = repo.school_info()?;
    if school.id != profile.school_id {
        return Err(Error::Forbidden);
    }
    let program = repo.program(actor.year())?;
    let mut authorized = vec![];
    for op in &cmd.operations {
        let (placement, student, class) = crate::services::enrollment::placement::managed(
            repo,
            actor,
            &op.student_class_enrollment_id,
        )?;
        let (offering, subject) = subject(&program, &class, &op.class_subject_id)?;
        authorized.push((op, placement, student, class, offering, subject))
    }
    if let Some(saved) = repo.selection_result(profile, &cmd)? {
        return Ok(saved);
    }
    let mut keys = std::collections::HashSet::new();
    for op in &cmd.operations {
        if !keys.insert((&op.student_class_enrollment_id, &op.class_subject_id)) {
            return Err(Error::Conflict(
                "DUPLICATE_SUBJECT_ENROLLMENT_OPERATION",
                "Only one selection per placement and subject is allowed in a batch".into(),
            ));
        }
    }
    let mut outcome = Outcome::default();
    for (_, _, _, _, o, _) in &authorized {
        if cmd.expected_revisions.get(o.id.as_str()) != Some(&o.participation_revision) {
            return Err(Error::Conflict(
                "SUBJECT_PARTICIPATION_REVISION_CONFLICT",
                "The subject roster changed. Reload before retrying".into(),
            ));
        }
        outcome
            .revisions
            .insert(o.id.to_string(), o.participation_revision);
    }
    let calendar = repo.periods()?;
    let years = repo.school_years()?;
    for (op, placement, student, class, offering, s) in authorized {
        if !s.is_optional {
            return Err(Error::Conflict(
                "COMPULSORY_SUBJECT_MANAGED",
                "Compulsory subject participation is managed automatically".into(),
            ));
        }
        let year = years
            .iter()
            .find(|y| y.id == placement.academic_year_id && y.school_id == school.id)
            .ok_or(Error::Forbidden)?;
        let context = SelectionWindow {
            placement: &placement,
            year,
            offering,
            periods: &calendar,
            zone: &school.time_zone,
        };
        let old = repo
            .selections(&placement.id)?
            .into_iter()
            .find(|p| p.class_subject_id == offering.id && p.deleted_at.is_none());
        let decision = context.decide(&op.selection, old.as_ref(), now, || {
            repo.next_selection_id()
        })?;
        let next = match decision {
            SelectionDecision::Retain => {
                outcome.enrollment_ids.push(old.ok_or(Error::Storage)?.id);
                continue;
            }
            SelectionDecision::Withdraw => {
                let Some(row) = &old else { continue };
                withdraw(repo, row, &student.id, &profile.actor_id, now)?;
                outcome.enrollment_ids.push(row.id.clone());
                None
            }
            SelectionDecision::Select(row) => {
                repo.save_selection(&row)?;
                outcome.enrollment_ids.push(row.id.clone());
                Some(row)
            }
        };
        let revision = outcome
            .revisions
            .get_mut(offering.id.as_str())
            .ok_or(Error::Storage)?;
        *revision = revision.checked_add(1).ok_or(Error::Storage)?;
        invalidate(repo, &class, &offering.id, old.as_ref(), next.as_ref(), now)?;
    }
    repo.commit_selection(profile, &cmd, &outcome)?;
    Ok(outcome)
}
