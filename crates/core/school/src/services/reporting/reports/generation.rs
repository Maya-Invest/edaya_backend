use super::*;

pub(super) fn pending(repo: &impl Reports, data: &EvaluationSet) -> Result<Vec<String>> {
    let ids = data.rows.iter().map(|s| s.id.clone()).collect::<Vec<_>>();
    Ok(repo
        .grade_corrections(&ids)?
        .into_iter()
        .filter(|c| {
            c.status == "pending"
                && c.changes
                    .iter()
                    .any(|a| data.marks.iter().any(|m| a.result_id == m.mark.id))
        })
        .map(|r| r.id)
        .collect())
}
pub(super) fn submitted(data: &EvaluationSet) -> (Vec<SourceSheet>, Vec<SourceMark>) {
    let sheets = data
        .rows
        .iter()
        .filter(|s| s.marks_status == Stage::Submitted)
        .map(|s| SourceSheet {
            assessment_id: s.id.clone(),
            revision: s.marks_revision,
        })
        .collect();
    let marks = data
        .marks
        .iter()
        .map(|m| SourceMark {
            result_id: m.mark.id.clone(),
            assessment_id: m.sheet.id.clone(),
            revision: m.mark.revision,
        })
        .collect();
    (sheets, marks)
}
pub(super) fn unsubmitted() -> Error {
    conflict(
        "REPORT_CARD_MARKS_NOT_SUBMITTED",
        "All applicable evaluation sheets must be submitted before publication",
    )
}
pub(super) fn updating() -> Error {
    conflict(
        "GRADING_UPDATE_IN_PROGRESS",
        "Wait for grading recalculation to finish",
    )
}
pub fn rank(repo: &impl Reports, row: &Report) -> Result<Report> {
    let r = row.current();
    let mut cohort =
        repo.report_rows(std::slice::from_ref(&r.class_group_id), Some(&r.period_id))?;
    cohort.retain(|other| {
        other.id != r.id
            && other.current().grading_policy_revision == r.grading_policy_revision
            && other.current().report_configuration_revision == r.report_configuration_revision
    });
    cohort.push(row.clone());
    let before = cohort.clone();
    rank_cohort(&mut cohort)?;
    for (prev, updated) in before.iter().zip(&cohort) {
        if updated.id == r.id || updated != prev {
            repo.store_report(updated)?
        }
    }
    cohort.pop().ok_or(Error::Storage)
}
pub fn generate(repo: &impl Reports, actor: &Actor, c: Generate, now: Instant) -> Result<Report> {
    let p = period(repo, actor, &c.period_id)?;
    actor.require_staff(&p.school_id)?;
    let class = group_at_end(repo, &c.student_id, &p)?;
    if !actor.report_access(GENERATE, &class, &c.student_id) {
        return Err(Error::Forbidden);
    }
    let existing = repo.reports_for(&c.student_id, &p.id)?.pop();
    if existing.is_none() && repo.report(&c.id)?.is_some() {
        return Err(Error::Forbidden);
    }
    if existing.as_ref().is_some_and(Report::published)
        && !actor.report_access(PUBLISH, &class, &c.student_id)
    {
        return Err(Error::Forbidden);
    }
    let result = build(repo, c, &class, &p, existing, now, false)?;
    rank(repo, &result)
}
pub fn build(
    repo: &impl Reports,
    c: Generate,
    class: &Class,
    p: &Period,
    existing: Option<Report>,
    now: Instant,
    background: bool,
) -> Result<Report> {
    let level = repo
        .grades()?
        .into_iter()
        .find(|g| g.id == class.grade_level_id && g.school_id == class.school_id)
        .ok_or(Error::Forbidden)?;
    let settings = level.settings(&p.academic_year_id);
    let previous = existing.as_ref().map(Report::current);
    let aggregation = c
        .aggregation
        .or_else(|| previous.and_then(|r| r.aggregation.clone()));
    let sources = Sources::load(
        repo,
        &c.student_id,
        p,
        aggregation,
        level.policy(&p.academic_year_id).map(|p| p.revision),
    )?;
    let aggregation = sources.capture(repo)?;
    let mut data = sources.for_grade(repo, &c.student_id, class, &level)?;
    let policy = data.policy.as_mut().ok_or_else(|| {
        conflict(
            "GRADING_POLICY_REQUIRED",
            "Configure grading for this grade level and academic year",
        )
    })?;
    if background {
        policy.status = Some("completed".into())
    }
    if policy.status.as_deref() != Some("completed") {
        return Err(updating());
    }
    let policy = policy.clone();
    let mut sections = data.sections(&class.id, true, &sources)?;
    if let Some(old) = previous {
        Section::preserve(&mut sections, old, settings.revision)?
    }
    let (_, value) = Section::weighted(&sections);
    let grading = value
        .map(|v| Calculation::describe(v, &policy))
        .transpose()?;
    let (source_assessments, source_marks) = submitted(&data);
    let id = existing
        .as_ref()
        .map(|r| r.id.clone())
        .unwrap_or(required(&c.id)?);
    let next = Report {
        id,
        source_assessments,
        source_marks,
        pending_correction_ids: pending(repo, &data)?,
        pending_assessment_ids: data
            .rows
            .iter()
            .filter(|r| r.marks_status != Stage::Submitted)
            .map(|s| s.id.clone())
            .collect(),
        calculation_stale: false,
        grading_policy_revision: Some(policy.revision),
        grade_level_id: class.grade_level_id.clone(),
        academic_year_id: p.academic_year_id.clone(),
        report_configuration_revision: settings.revision,
        attendance_summary: repo.report_attendance(&c.student_id, &sources.published)?,
        assessment_result_count: data
            .marks
            .iter()
            .filter(|m| sources.published.iter().any(|p| p.id == m.sheet.period_id))
            .count(),
        overall_average: grading.as_ref().map(|g| g.reported_value),
        grading,
        rank: existing
            .as_ref()
            .filter(|r| !r.published())
            .and_then(|r| r.rank),
        class_size: existing.as_ref().and_then(|r| r.class_size),
        pass_threshold: settings.pass_threshold,
        version: previous
            .map_or(0, |r| r.version)
            .checked_add(1)
            .ok_or(Error::Storage)?,
        student_id: c.student_id,
        class_group_id: class.id.clone(),
        period_id: p.id.clone(),
        status: "draft".into(),
        generated_at: existing
            .as_ref()
            .map(|r| r.generated_at)
            .or(c.generated_at)
            .unwrap_or(now),
        published_at: None,
        teacher_comment: previous.and_then(|r| r.teacher_comment.clone()),
        principal_comment: previous.and_then(|r| r.principal_comment.clone()),
        section_results: sections,
        publication_history: vec![],
        revised_draft: None,
        aggregation,
    };
    if let Some(mut row) = existing.filter(Report::published) {
        row.revised_draft = Some(Box::new(next));
        return Ok(row);
    }
    Ok(next)
}
