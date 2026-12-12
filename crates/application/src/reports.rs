use crate::results::Sources;
use crate::{
    placement::Rosters,
    results::{EvaluationSet, Results, group_at_end},
};
use edaya_authorization::Actor;
use edaya_domain::{
    assessments::{Calculation, Stage, conflict, required},
    catalog::Period,
    results::*,
    *,
};

#[derive(Clone, Copy)]
pub enum Command<'a> {
    Comment(&'a Comments),
    Publish(&'a Publish),
}
pub trait Reports: Results + Rosters {
    fn report(&self, id: &str) -> Result<Option<Report>>;
    fn report_rows(&self, classes: &[ClassId], period: Option<&str>) -> Result<Vec<Report>>;
    fn store_report(&self, value: &Report) -> Result<()>;
    fn report_attendance(&self, student: &StudentId, periods: &[Period]) -> Result<Attendance>;
    fn prior_report_command(&self, p: &Profile, c: Command<'_>) -> Result<Option<String>>;
    fn record_report_command(
        &self,
        p: &Profile,
        c: Command<'_>,
        id: &str,
        issue: bool,
        now: Instant,
    ) -> Result<()>;
}
const GENERATE: &str = "REPORT_CARD_GENERATE";
const PUBLISH: &str = "REPORT_CARD_PUBLISH";
pub fn period(repo: &impl Reports, actor: &Actor, id: &str) -> Result<Period> {
    repo.periods()?
        .into_iter()
        .find(|r| {
            r.id == id
                && r.school_id == actor.profile().school_id
                && actor.year().is_none_or(|y| *y == r.academic_year_id)
        })
        .ok_or(Error::Forbidden)
}
fn visible(actor: &Actor, class: &Class, report: &Report) -> bool {
    if class.school_id != actor.profile().school_id
        || report.class_group_id != class.id
        || report.academic_year_id != class.academic_year_id
        || actor.year().is_some_and(|y| *y != report.academic_year_id)
    {
        return false;
    }
    if actor.profile().kind == Kind::Guardian {
        return report.published() && actor.require_child(&report.student_id).is_ok();
    }
    ["REPORT_CARD_READ", "GRADE_READ"]
        .iter()
        .any(|key| actor.report_access(key, class, &report.student_id))
}
fn project(actor: &Actor, mut row: Report) -> Report {
    if actor.profile().kind == Kind::Guardian {
        row.revised_draft = None;
        row.publication_history.clear()
    }
    if row.calculation_stale {
        row.rank = None;
        row.class_size = None;
        Section::visit(&mut row.section_results, &mut |s| {
            s.rank = None;
            s.participant_count = None
        })
    }
    row
}
pub fn list(repo: &impl Reports, actor: &Actor) -> Result<Vec<Report>> {
    if actor.profile().kind != Kind::Guardian
        && !actor
            .profile()
            .grants
            .iter()
            .any(|g| matches!(g.permission.as_str(), "REPORT_CARD_READ" | "GRADE_READ"))
    {
        return Err(Error::Forbidden);
    }
    let classes = repo
        .classes()?
        .into_iter()
        .filter(|c| {
            c.school_id == actor.profile().school_id
                && actor.year().is_none_or(|y| *y == c.academic_year_id)
        })
        .collect::<Vec<_>>();
    let rows = repo.report_rows(
        &classes.iter().map(|c| c.id.clone()).collect::<Vec<_>>(),
        None,
    )?;
    rows.into_iter()
        .filter(|r| classes.iter().any(|c| visible(actor, c, r)))
        .map(|r| Ok(project(actor, repo.visible_report(r)?)))
        .collect()
}
fn pending(repo: &impl Reports, data: &EvaluationSet) -> Result<Vec<String>> {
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
fn submitted(data: &EvaluationSet) -> (Vec<SourceSheet>, Vec<SourceMark>) {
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
fn unsubmitted() -> Error {
    conflict(
        "REPORT_CARD_MARKS_NOT_SUBMITTED",
        "All applicable evaluation sheets must be submitted before publication",
    )
}
fn updating() -> Error {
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
    let mut data = sources.evaluations(repo, &c.student_id, class)?;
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
    repo: &impl crate::documents::Documents,
    actor: &Actor,
    c: Publish,
    now: Instant,
) -> Result<Report> {
    required(&c.id)?;
    let p = period(repo, actor, &c.period_id)?;
    actor.require_staff(&p.school_id)?;
    let mut stored = repo.reports_for(&c.student_id, &p.id)?.pop();
    let class = match &stored {
        Some(row) => repo.class(&row.class_group_id)?,
        None => group_at_end(repo, &c.student_id, &p)?,
    };
    if !actor.report_access(PUBLISH, &class, &c.student_id) {
        return Err(Error::Forbidden);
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
    let data = sources.evaluations(repo, &c.student_id, &class)?;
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
    crate::documents::queue_report(repo, actor.profile(), &published, None, now)?;
    repo.record_report_command(actor.profile(), key, &published.id, true, now)?;
    Ok(published)
}
pub struct Roster {
    pub items: Vec<(String, Student, Option<Report>)>,
    pub matched: usize,
    pub generated: usize,
    pub published: usize,
    pub filled: usize,
    pub remaining: usize,
    pub missing_values: bool,
    pub missing_grading: bool,
}
pub fn roster(
    repo: &impl Reports,
    actor: &Actor,
    q: &RosterQuery,
    after: Option<(String, String)>,
) -> Result<Roster> {
    let p = period(repo, actor, &q.period_id)?;
    let class = repo.class(&q.class_group_id)?;
    let kind = actor.profile().kind;
    if class.academic_year_id != p.academic_year_id
        || class.school_id != p.school_id
        || !matches!(kind, Kind::Staff | Kind::Teacher)
    {
        return Err(Error::Forbidden);
    }
    if q.q.as_ref().is_some_and(|s| s.chars().count() > 200)
        || !matches!(q.view.as_deref(), None | Some("summary" | "roster"))
        || !matches!(
            q.status.as_deref(),
            None | Some("published" | "draft" | "none")
        )
    {
        return Err(Error::Invalid("Invalid class report filter"));
    }
    let can_read = |key: &str| {
        let scope = actor.student_scope(key, &p.academic_year_id, std::slice::from_ref(&class));
        scope.all || !scope.ids.is_empty() || !scope.classes.is_empty()
    };
    if !(can_read("STUDENT_READ") && can_read("ENROLLMENT_READ")
        || can_read("REPORT_CARD_READ")
        || can_read("GRADE_READ"))
    {
        return Err(Error::Forbidden);
    }
    let reports = repo
        .report_rows(std::slice::from_ref(&class.id), Some(&p.id))?
        .into_iter()
        .filter(|r| visible(actor, &class, r))
        .collect::<Vec<_>>();
    let mut page = Roster {
        items: vec![],
        matched: 0,
        generated: reports.len(),
        published: 0,
        filled: 0,
        remaining: 0,
        missing_values: false,
        missing_grading: false,
    };
    for report in &reports {
        let needs =
            |s| kind != Kind::Teacher || actor.report_comment(&class, &report.student_id, s);
        let missing = usize::from(
            needs(None)
                && report
                    .teacher_comment
                    .as_ref()
                    .is_none_or(|s| s.trim().is_empty()),
        ) + Section::flat(&report.section_results)
            .iter()
            .filter(|s| needs(Some(s)) && s.comment.as_ref().is_none_or(|s| s.trim().is_empty()))
            .count();
        page.published += usize::from(report.published());
        page.remaining += missing;
        page.filled += usize::from(missing == 0);
    }
    if q.view.as_deref() == Some("summary") {
        return Ok(page);
    }
    let query = q.q.as_deref().unwrap_or_default().to_lowercase();
    let after = after
        .map(|(name, id)| directory::french_sort_key(&name).map(|key| (key, id)))
        .transpose()?;
    let mut ordered = Vec::new();
    for pupil in repo.active_students(&class.id)? {
        if !["STUDENT_READ", "ENROLLMENT_READ"]
            .iter()
            .all(|key| actor.report_access(key, &class, &pupil.id))
        {
            continue;
        }
        let name = format!("{} {}", pupil.first_name, pupil.last_name)
            .trim()
            .to_owned();
        let row = reports.iter().find(|r| r.student_id == pupil.id);
        if !name.to_lowercase().contains(&query)
            || q.status
                .as_ref()
                .is_some_and(|s| s != row.map_or("none", |r| r.status.as_str()))
        {
            continue;
        }
        if let Some(r) = row {
            page.missing_values |= r.rank.is_none()
                || r.class_size.is_none()
                || r.rank > r.class_size
                || r.overall_average.is_none() && r.grading.is_none();
            page.missing_grading |= r.overall_average.is_some() && r.grading.is_none();
            for s in Section::flat(&r.section_results) {
                if s.weight > 0. && s.grading.is_none() {
                    page.missing_values |= s.average.is_none();
                    page.missing_grading |= s.average.is_some()
                }
            }
        }
        page.matched += 1;
        let key = (directory::french_sort_key(&name)?, pupil.id.to_string());
        if after.as_ref().is_none_or(|a| *a < key) {
            ordered.push((key, (name, pupil, row.cloned())))
        }
    }
    ordered.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    page.items = ordered.into_iter().map(|(_, item)| item).collect();
    Ok(page)
}
