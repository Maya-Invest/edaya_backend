use super::*;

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
        crate::services::reporting::invalidation::configuration_changed(repo, grade, year)?;
        repo.commit_edit(actor.profile(), edit, None, now)?;
    }
    read(repo, actor, grade, year)
}
// The policy and its cursor are committed together. Each alarm reads the active
// revision again, so an older job cannot replace a newer configuration.
