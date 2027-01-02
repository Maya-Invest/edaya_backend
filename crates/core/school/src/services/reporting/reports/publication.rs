use super::*;

pub fn comment(
    repo: &impl Reports,
    actor: &Actor,
    c: Comments,
    section: bool,
    now: Instant,
) -> Result<Report> {
    if section != c.sections.is_some()
        || section == c.teacher_comment.is_some()
        || required(&c.request_id)?.chars().count() > 200
    {
        return Err(Error::Invalid("Invalid comment request"));
    }
    let mut row = repo
        .report(&c.id)?
        .ok_or_else(|| conflict("REPORT_CARD_NOT_FOUND", "Report card not found"))?;
    let class = repo.class(&row.class_group_id)?;
    if !visible(actor, &class, &row) {
        return Err(Error::Forbidden);
    }
    let mut next = row.clone();
    next.patch(&c, |s| actor.report_comment(&class, &row.student_id, s))?;
    let key = Command::Comment(&c);
    if repo.prior_report_command(actor.profile(), key)?.is_some() {
        return Ok(row);
    }
    if row.published() {
        return Err(conflict(
            "PUBLISHED_REPORT_CARD_IMMUTABLE",
            "Published report cards are immutable",
        ));
    }
    if row.version != c.expected_version {
        return Err(conflict(
            "REPORT_CARD_VERSION_CONFLICT",
            "The report card changed. Reload before applying this comment",
        ));
    }
    next.revise()?;
    row = next;
    repo.store_report(&row)?;
    repo.record_report_command(actor.profile(), key, &row.id, false, now)?;
    Ok(row)
}
pub fn publish(
    repo: &impl crate::ports::documents::Documents,
    actor: &Actor,
    c: Publish,
    now: Instant,
) -> Result<Report> {
    required(&c.id)?;
    let p = period(repo, actor, &c.period_id)?;
    actor.require_staff(&p.school_id)?;
    let mut stored = repo.reports_for(&c.student_id, &p.id)?.pop();
    let mut class = match &stored {
        Some(row) => repo.class(&row.class_group_id)?,
        None => group_at_end(repo, &c.student_id, &p)?,
    };
    if !actor.report_access(PUBLISH, &class, &c.student_id) {
        return Err(Error::Forbidden);
    }
    // A retry can return the publication and its revised draft together.
    if let Some(draft) = stored.as_ref().and_then(|row| row.revised_draft.as_deref())
        && draft.class_group_id != class.id
    {
        class = repo.class(&draft.class_group_id)?;
        if !actor.report_access(PUBLISH, &class, &c.student_id) {
            return Err(Error::Forbidden);
        }
    }
    let key = Command::Publish(&c);
    if let Some(id) = repo.prior_report_command(actor.profile(), key)? {
        return stored.filter(|r| r.id == id).ok_or(Error::Forbidden);
    }
    let existing = stored.take().ok_or_else(|| {
        conflict(
            "REPORT_REVIEW_REQUIRED",
            "Generate and review the current report draft before publication",
        )
    })?;
    if existing.published() && existing.revised_draft.is_none() {
        repo.record_report_command(actor.profile(), key, &existing.id, false, now)?;
        return Ok(existing);
    }
    existing.validate_review(&c)?;
    let draft = existing.current();
    let sources = Sources::load(repo, &c.student_id, &p, draft.aggregation.clone(), None)?;
    if !sources.ready {
        return Err(conflict(
            "AGGREGATED_REPORT_CARD_SOURCES_NOT_READY",
            "Review and republish contributing reports first",
        ));
    }
    if sources.reports().is_some() && sources.capture(repo)? != draft.aggregation {
        return Err(stale());
    }
    if draft.aggregation.is_none() && !p.is_published {
        return Err(conflict(
            "ACADEMIC_PERIOD_NOT_PUBLISHED",
            "Publish the academic period first",
        ));
    }
    if !draft.pending_assessment_ids.is_empty() {
        return Err(unsubmitted());
    }
    let level = repo
        .grades()?
        .into_iter()
        .find(|g| g.id == class.grade_level_id && g.school_id == class.school_id)
        .ok_or(Error::Forbidden)?;
    if level.settings(&p.academic_year_id).revision != draft.report_configuration_revision {
        return Err(conflict(
            "REPORT_CONFIGURATION_REVISION_CONFLICT",
            "Regenerate the report after the configuration change",
        ));
    }
    let data = sources.for_grade(repo, &c.student_id, &class, &level)?;
    if !data.policy.as_ref().is_some_and(|policy| {
        Some(policy.revision) == draft.grading_policy_revision
            && policy.status.as_deref() == Some("completed")
    }) {
        return Err(updating());
    }
    if data.rows.iter().any(|s| s.marks_status != Stage::Submitted) {
        return Err(unsubmitted());
    }
    let (sheets, marks) = submitted(&data);
    if sheets.len() != draft.source_assessments.len()
        || marks.len() != draft.source_marks.len()
        || sheets.iter().any(|s| !draft.source_assessments.contains(s))
        || marks.iter().any(|m| !draft.source_marks.contains(m))
    {
        return Err(stale());
    }
    if !pending(repo, &data)?.is_empty() {
        return Err(conflict(
            "REPORT_CARD_CORRECTIONS_PENDING",
            "Resolve pending corrections for this student before publication",
        ));
    }
    let published = existing.publish(c.published_at.unwrap_or(now));
    repo.store_report(&published)?;
    crate::services::documents::queue_report(repo, actor.profile(), &published, None, now)?;
    repo.record_report_command(actor.profile(), key, &published.id, true, now)?;
    Ok(published)
}
