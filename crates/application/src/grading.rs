use crate::reports::Reports;
use edaya_authorization::Actor;
use edaya_domain::{
    assessments::{Calculation, Entry, Mark, conflict, required},
    catalog::{AcademicYear, Grade, GradeScale, ProgressCursor, ReportSetting},
    grading::*,
    onboarding::curriculum::ReportModule,
    teaching::Subject,
    *,
};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy)]
pub enum Edit<'a> {
    Scale(&'a ScaleEdit),
    Policy(&'a PolicyEdit),
    Report(&'a ReportEdit),
}
pub trait Grading: Reports {
    fn scales(&self) -> Result<Vec<GradeScale>>;
    fn store_scale(&self, s: &GradeScale, delete: bool) -> Result<()>;
    fn previous_edit(&self, p: &Profile, edit: Edit<'_>) -> Result<Option<Option<GradeScale>>>;
    fn commit_edit(
        &self,
        p: &Profile,
        edit: Edit<'_>,
        deleted: Option<&GradeScale>,
        now: Instant,
    ) -> Result<()>;
    fn update_grade(&self, level: &Grade) -> Result<()>;
    fn any_module(&self, id: &str) -> Result<Option<ReportModule>>;
    fn report_modules(&self) -> Result<Vec<ReportModule>>;
    fn save_module(&self, m: &ReportModule) -> Result<()>;
    fn delete_module(&self, id: &str) -> Result<()>;
    fn save_curriculum_subject(&self, subject: &Subject) -> Result<()>;
    fn category_names(&self) -> Result<HashMap<String, String>>;
    fn invalidate_drafts(&self, grade: &GradeId, year: &YearId) -> Result<()>;
    fn pending_reports(
        &self,
        grade: &GradeId,
        year: &YearId,
        revision: u32,
        annual: bool,
    ) -> Result<Vec<results::Report>>;
    fn marks_page(
        &self,
        grade: &GradeId,
        year: &YearId,
        after: &str,
        limit: usize,
    ) -> Result<Vec<(Mark, f64)>>;
}
const CONFIG: &str = "REPORT_CARD_CONFIGURE";
const SCALE: &str = "GRADE_SCALE_CONFIGURE";
const VIEW: &[&str] = &[
    "ACADEMIC_CATALOG_READ",
    "ACADEMIC_CATALOG_MANAGE",
    CONFIG,
    "ACADEMIC_PROGRAM_READ",
    "ACADEMIC_PROGRAM_MANAGE",
    "REPORT_CARD_GENERATE",
];
pub fn scales(repo: &impl Grading, actor: &Actor) -> Result<Vec<GradeScale>> {
    if ![SCALE, CONFIG, "GRADE_READ"]
        .iter()
        .any(|a| actor.school_grant(a))
    {
        return Err(Error::Forbidden);
    }
    Ok(repo
        .scales()?
        .into_iter()
        .filter(|s| s.school_id == actor.profile().school_id)
        .collect())
}
pub fn scale(repo: &impl Grading, actor: &Actor, c: ScaleEdit, now: Instant) -> Result<GradeScale> {
    let p = actor.profile();
    if p.kind != Kind::Staff || !actor.school_grant(SCALE) {
        return Err(Error::Forbidden);
    }
    required(&c.request_id)?;
    required(&c.id)?;
    let stored = repo.scales()?.into_iter().find(|s| s.id == c.id);
    if stored.as_ref().is_some_and(|s| s.school_id != p.school_id) {
        return Err(Error::Forbidden);
    }
    let edit = Edit::Scale(&c);
    if let Some(replay) = repo.previous_edit(p, edit)? {
        return replay.or(stored).ok_or(Error::Missing);
    }
    let used = repo
        .grades()?
        .iter()
        .any(|g| g.grading_policies.iter().any(|p| p.scale.id == c.id));
    let row = c.apply(&p.school_id, stored, used, now, || repo.generate_id())?;
    let delete = c.action == ScaleAction::Delete;
    repo.store_scale(&row, delete)?;
    repo.commit_edit(p, edit, delete.then_some(&row), now)?;
    Ok(row)
}
pub fn report_modules(repo: &impl Grading, actor: &Actor) -> Result<Vec<ReportModule>> {
    Ok(repo
        .report_modules()?
        .into_iter()
        .filter(|row| {
            row.school_id == actor.profile().school_id
                && actor
                    .year()
                    .is_none_or(|year| year == &row.academic_year_id)
                && VIEW.iter().any(|access| {
                    actor.grade_access(access, &row.grade_level_id, &row.academic_year_id)
                })
        })
        .collect())
}
fn scope(
    repo: &impl Grading,
    actor: &Actor,
    grade: &GradeId,
    year: &YearId,
    write: bool,
) -> Result<(Grade, AcademicYear)> {
    if if write {
        actor.profile().kind != Kind::Staff || !actor.grade_access(CONFIG, grade, year)
    } else {
        !VIEW.iter().any(|a| actor.grade_access(a, grade, year))
    } {
        return Err(Error::Forbidden);
    }
    let school = &actor.profile().school_id;
    let level = repo
        .grades()?
        .into_iter()
        .find(|r| r.id == *grade && r.school_id == *school)
        .ok_or(Error::Forbidden)?;
    let year = repo
        .school_years()?
        .into_iter()
        .find(|r| r.id == *year && r.school_id == *school)
        .ok_or(Error::Forbidden)?;
    Ok((level, year))
}
pub fn policy(
    repo: &impl Grading,
    actor: &Actor,
    c: PolicyEdit,
    retry: bool,
    now: Instant,
) -> Result<Grade> {
    required(&c.request_id)?;
    if retry == c.scale_id.is_some() || retry == c.confirmed.is_some() {
        return Err(Error::Invalid("Invalid grading configuration"));
    }
    let (mut level, y) = scope(repo, actor, &c.grade_level_id, &c.academic_year_id, true)?;
    if y.status != "published" || now < y.start_date || now > y.end_date {
        return Err(conflict(
            "GRADING_CURRENT_YEAR_REQUIRED",
            "Grading changes apply only to the current published academic year",
        ));
    }
    let edit = Edit::Policy(&c);
    if repo.previous_edit(actor.profile(), edit)?.is_some() {
        return Ok(level);
    }
    let scale = if let Some(id) = &c.scale_id {
        Some(
            repo.scales()?
                .into_iter()
                .find(|s| s.id == *id && s.school_id == level.school_id)
                .ok_or(Error::Forbidden)?,
        )
    } else {
        None
    };
    c.apply(&mut level, scale, repo.generate_id())?;
    repo.update_grade(&level)?;
    repo.commit_edit(actor.profile(), edit, None, now)?;
    Ok(level)
}
pub struct Configuration {
    pub grade: GradeId,
    pub settings: ReportSetting,
    pub modules: Vec<ReportModule>,
    pub subjects: Vec<Subject>,
    pub names: HashMap<String, String>,
}
pub fn read(
    repo: &impl Grading,
    actor: &Actor,
    grade: &GradeId,
    year: &YearId,
) -> Result<Configuration> {
    let (level, _) = scope(repo, actor, grade, year, false)?;
    let subjects = repo
        .program(Some(year))?
        .subjects
        .into_iter()
        .filter(|s| {
            s.grade_level_id == *grade
                && s.academic_year_id == *year
                && s.school_id == level.school_id
        })
        .collect();
    Ok(Configuration {
        grade: grade.clone(),
        settings: level.settings(year),
        subjects,
        names: repo.category_names()?,
        modules: repo.modules(grade, year)?,
    })
}
fn module(
    repo: &impl Grading,
    c: &ReportEdit,
    id: &str,
    school: &SchoolId,
) -> Result<Option<ReportModule>> {
    let found = repo.any_module(id)?;
    if found.as_ref().is_some_and(|m| {
        m.school_id != *school
            || m.grade_level_id != c.grade_level_id
            || m.academic_year_id != c.academic_year_id
    }) {
        return Err(Error::Forbidden);
    }
    Ok(found)
}
fn revise_modules(
    repo: &impl Grading,
    level: &Grade,
    c: &ReportEdit,
    action: ModuleAction,
    now: Instant,
) -> Result<()> {
    let year = &c.academic_year_id;
    let lookup = |id: &str| module(repo, c, id, &level.school_id);
    let mut subjects = repo.program(Some(year))?.subjects;
    subjects.retain(|s| {
        s.school_id == level.school_id
            && s.grade_level_id == level.id
            && s.academic_year_id == *year
    });
    match action {
        ModuleAction::Save => {
            let input = c
                .module
                .as_ref()
                .ok_or_else(|| conflict("REPORT_MODULE_REQUIRED", "Provide module details"))?;
            let before = lookup(&input.id)?;
            repo.save_module(&input.build(before.as_ref(), level, year, now)?)?
        }
        ModuleAction::Delete => {
            let id = c
                .module_id
                .as_deref()
                .ok_or_else(|| conflict("REPORT_MODULE_REQUIRED", "Choose a module"))?;
            lookup(id)?.ok_or(Error::Forbidden)?;
            for s in &mut subjects {
                if s.report_module_id.as_deref() == Some(id) {
                    s.report_module_id = None;
                    repo.save_curriculum_subject(s)?
                }
            }
            repo.delete_module(id)?
        }
        ModuleAction::Reorder => {
            let mut seen = HashSet::new();
            for order in &c.module_orders {
                if order.order == 0 {
                    return Err(Error::Invalid("Invalid module order"));
                }
                if !seen.insert(&order.module_id) {
                    return Err(conflict(
                        "REPORT_MODULE_DUPLICATED",
                        "Specify each module once per reorder command",
                    ));
                }
                let mut row = lookup(&order.module_id)?.ok_or(Error::Forbidden)?;
                row.order = order.order;
                repo.save_module(&row)?
            }
        }
        ModuleAction::Assign => {}
    }
    let mut seen = HashSet::new();
    for assignment in &c.assignments {
        if !seen.insert(&assignment.subject_id) {
            return Err(conflict(
                "REPORT_SUBJECT_DUPLICATED",
                "Assign each subject once per command",
            ));
        }
        let row = subjects
            .iter_mut()
            .find(|s| s.id == assignment.subject_id)
            .ok_or(Error::Forbidden)?;
        if let Some(id) = &assignment.module_id {
            lookup(id)?.ok_or(Error::Forbidden)?;
        }
        row.report_module_id = assignment.module_id.clone();
        if let Some(order) = assignment.order {
            row.report_order = order
        }
        repo.save_curriculum_subject(row)?
    }
    Ok(())
}
pub fn configure(
    repo: &impl Grading,
    actor: &Actor,
    c: ReportEdit,
    modules: bool,
    now: Instant,
) -> Result<Configuration> {
    let grade = &c.grade_level_id;
    let year = &c.academic_year_id;
    required(&c.request_id)?;
    if modules != c.action.is_some()
        || c.request_id.chars().count() > 200
        || c.assignments.len() > 500
        || c.module_orders.len() > 200
    {
        return Err(Error::Invalid("Invalid report configuration"));
    }
    let (mut level, _) = scope(repo, actor, grade, year, true)?;
    let edit = Edit::Report(&c);
    if repo.previous_edit(actor.profile(), edit)?.is_none() {
        let mut settings = level.settings(year);
        if settings.revision != c.expected_revision {
            return Err(conflict(
                "REPORT_CONFIGURATION_REVISION_CONFLICT",
                "Reload the subjects and modules before saving",
            ));
        }
        if let Some(action) = c.action {
            revise_modules(repo, &level, &c, action, now)?
        } else {
            if let Some(value) = c.pass_threshold {
                settings.pass_threshold = value
            }
            if let Some(score) = settings.pass_threshold {
                level
                    .policy(year)
                    .ok_or_else(|| {
                        conflict(
                            "INVALID_REPORT_PASS_THRESHOLD",
                            "Passing threshold must match the grading scale bounds and precision",
                        )
                    })?
                    .scale
                    .check_threshold(score)?
            }
        }
        level.revise_settings(settings)?;
        repo.update_grade(&level)?;
        repo.invalidate_drafts(grade, year)?;
        repo.commit_edit(actor.profile(), edit, None, now)?;
    }
    read(repo, actor, grade, year)
}
// The policy and its cursor are committed together. Each alarm reads the active
// revision again, so an older job cannot replace a newer configuration.
pub fn advance(repo: &impl Grading, now: Instant) -> Result<bool> {
    const LIMIT: usize = 50;
    for mut level in repo.grades()? {
        let Some(index) = level.grading_policies.iter().position(|p| {
            p.work_id.is_some()
                && p.status.as_deref() == Some("updating")
                && level
                    .policy(&p.academic_year_id)
                    .is_some_and(|fresh| p.revision == fresh.revision)
        }) else {
            continue;
        };
        let policy = &mut level.grading_policies[index];
        let year = &policy.academic_year_id;
        if !repo.school_years()?.iter().any(|y| {
            y.id == *year
                && y.school_id == level.school_id
                && y.status == "published"
                && now >= y.start_date
                && now <= y.end_date
        }) {
            policy.status = Some("failed".into());
            policy.failure_code = Some("GRADING_UPDATE_FAILED".into());
            repo.update_grade(&level)?;
            return Ok(true);
        }
        let mut cursor = policy
            .cursor
            .clone()
            .unwrap_or_else(|| ProgressCursor::phase("marks"));
        match cursor.phase.as_str() {
            "marks" => {
                let page = repo.marks_page(&level.id, year, &cursor.after_id, LIMIT)?;
                let size = page.len();
                for (mut mark, maximum) in page {
                    if mark.original_entry.is_none() {
                        mark.original_entry = mark.score.map(|value| Entry {
                            kind: "numeric".into(),
                            value,
                            maximum,
                        });
                    }
                    mark.calculation = mark
                        .original_entry
                        .as_ref()
                        .filter(|_| {
                            !matches!(
                                mark.designation,
                                Some(
                                    assessments::Designation::Absent
                                        | assessments::Designation::Exempt
                                )
                            )
                        })
                        .map(|entry| {
                            Calculation::describe(
                                entry.value / entry.maximum * policy.scale.max_score,
                                policy,
                            )
                        })
                        .transpose()?;
                    repo.store_result(&mark)?;
                    cursor.after_id = mark.id
                }
                if size < LIMIT {
                    cursor = ProgressCursor::phase("reports")
                }
            }
            "reports" | "annual" => {
                let annual = cursor.phase == "annual";
                let batch = repo.pending_reports(&level.id, year, policy.revision, annual)?;
                let full = batch.len() == 5;
                for report in batch {
                    let p = repo
                        .periods()?
                        .into_iter()
                        .find(|p| {
                            p.id == report.period_id
                                && p.school_id == level.school_id
                                && p.academic_year_id == *year
                        })
                        .ok_or(Error::Storage)?;
                    let class = repo.class(&report.class_group_id)?;
                    let input = results::Generate {
                        id: report.id.clone(),
                        period_id: p.id.clone(),
                        student_id: report.student_id.clone(),
                        generated_at: None,
                        aggregation: report.aggregation.clone(),
                    };
                    let built =
                        crate::reports::build(repo, input, &class, &p, Some(report), now, true);
                    match built {
                        Ok(row) => {
                            cursor.after_id = row.id.clone();
                            repo.store_report(&row)?
                        }
                        Err(Error::Storage) => return Err(Error::Storage),
                        Err(_) => {
                            policy.status = Some("failed".into());
                            policy.failure_code = Some("GRADING_UPDATE_FAILED".into());
                            repo.update_grade(&level)?;
                            return Ok(true);
                        }
                    }
                }
                if !full {
                    cursor = ProgressCursor::phase(if annual { "rankings" } else { "annual" })
                }
            }
            "rankings" => {
                if !repo
                    .pending_reports(&level.id, year, policy.revision, false)?
                    .is_empty()
                    || !repo
                        .pending_reports(&level.id, year, policy.revision, true)?
                        .is_empty()
                {
                    cursor = ProgressCursor::phase("reports")
                } else {
                    let mut classes = repo
                        .classes()?
                        .into_iter()
                        .filter(|c| {
                            c.academic_year_id == *year
                                && c.school_id == level.school_id
                                && c.grade_level_id == level.id
                                && c.id.as_str() > cursor.class_id.as_str()
                        })
                        .collect::<Vec<_>>();
                    classes.sort_by(|a, b| a.id.as_str().cmp(b.id.as_str()));
                    if let Some(class) = classes.first() {
                        let mut groups = HashMap::new();
                        for r in repo.report_rows(std::slice::from_ref(&class.id), None)? {
                            let snapshot = r.current();
                            if snapshot.grading_policy_revision == Some(policy.revision) {
                                groups
                                    .entry((
                                        snapshot.period_id.clone(),
                                        snapshot.report_configuration_revision,
                                    ))
                                    .or_insert_with(Vec::new)
                                    .push(r);
                            }
                        }
                        for cohort in groups.values_mut() {
                            let original = cohort.clone();
                            results::rank_cohort(cohort)?;
                            for (a, b) in original.iter().zip(cohort) {
                                if a != b {
                                    repo.store_report(b)?;
                                }
                            }
                        }
                        cursor.class_id = class.id.to_string()
                    }
                    if classes.len() <= 1 {
                        cursor = ProgressCursor::phase("done")
                    }
                }
            }
            _ => return Err(Error::Storage),
        }
        let done = cursor.phase == "done";
        policy.cursor = Some(cursor);
        policy.work_id = (!done).then(|| repo.generate_id());
        policy.status = Some(if done { "completed" } else { "updating" }.into());
        repo.update_grade(&level)?;
        return Ok(true);
    }
    Ok(false)
}
