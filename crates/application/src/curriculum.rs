use crate::{
    Session, grading::Grading, intake::Intake, logbook::Logbook, participation::Selections,
};
use edaya_authorization::Actor;
use edaya_domain::{
    catalog::{Grade, StaffMember},
    curriculum::*,
    teaching::{ClassSubject, Subject},
    *,
};
use std::{collections::HashMap, slice::from_ref};
mod offerings;
pub use offerings::{offer, reject_delete, timetable};
pub trait Curriculum: Grading + Intake + Logbook + Selections {
    fn categories(&self) -> Result<Vec<Category>>;
    fn save_category(&self, v: &Category) -> Result<()>;
    fn remove_category(&self, id: &str) -> Result<()>;
    fn category_has_subjects(&self, id: &str) -> Result<bool>;
    fn save_level(&self, v: &Grade) -> Result<()>;
    fn level_in_use(&self, g: &GradeId) -> Result<bool>;
    fn delete_level(&self, g: &GradeId) -> Result<()>;
    fn write_class(&self, v: &Class) -> Result<()>;
    fn class_in_use(&self, id: &ClassId) -> Result<bool>;
    fn delete_class(&self, id: &ClassId) -> Result<()>;
    fn class_placements(&self, id: &ClassId) -> Result<Vec<Enrollment>>;
    fn subject_row(&self, id: &AcademicSubjectId) -> Result<Option<Subject>>;
    fn delete_subject(&self, id: &AcademicSubjectId) -> Result<()>;
    fn subject_offerings(&self, id: &AcademicSubjectId) -> Result<Vec<ClassSubject>>;
    fn offering_row(&self, id: &OfferingId) -> Result<Option<ClassSubject>>;
    fn offering_in_use(&self, id: &OfferingId) -> Result<bool>;
    fn insert_offering(&self, v: &ClassSubject) -> Result<()>;
    fn delete_offering(&self, id: &OfferingId) -> Result<()>;
    fn future_assessments(&self, id: &OfferingId, at: Instant) -> Result<bool>;
    fn protected_lesson(&self, id: &LessonId) -> Result<bool>;
}
fn allow(ok: bool) -> Result<()> {
    if ok { Ok(()) } else { Err(Error::Forbidden) }
}
fn denied(code: &'static str, message: &str) -> Error {
    Error::Conflict(code, message.into())
}
fn require(a: &Actor, permission: &str) -> Result<()> {
    a.require_staff(&a.profile().school_id)?;
    allow(a.school_grant(permission))
}
fn year(repo: &impl Curriculum, a: &Actor, id: &YearId) -> Result<()> {
    a.require_staff(&a.profile().school_id)?;
    allow(a.year().is_none_or(|y| y == id) && repo.has_year(id)?)
}
pub fn categories(repo: &impl Curriculum, a: &Actor) -> Result<Vec<Category>> {
    require(a, "ACADEMIC_CATALOG_READ")?;
    let rows = repo.categories()?;
    allow(rows.iter().all(|r| r.school_id == a.profile().school_id))?;
    Ok(rows)
}
pub fn category(
    repo: &impl Curriculum,
    a: &Actor,
    q: CategoryInput,
    at: Instant,
) -> Result<Category> {
    require(a, "ACADEMIC_CATALOG_MANAGE")?;
    let old = repo.categories()?.into_iter().find(|r| r.id == q.id.trim());
    let v = q.prepare(a.profile().school_id.clone(), old, at)?;
    repo.save_category(&v)?;
    Ok(v)
}
pub fn drop_category(repo: &impl Curriculum, a: &Actor, id: &str) -> Result<()> {
    require(a, "ACADEMIC_CATALOG_MANAGE")?;
    let old = repo
        .categories()?
        .into_iter()
        .find(|v| v.id == id)
        .ok_or(Error::Missing)?;
    a.require_staff(&old.school_id)?;
    if repo.category_has_subjects(id)? {
        return Err(Error::Conflict(
            "SUBJECT_CATEGORY_IN_USE",
            format!("Subject category {} is still used by a subject", old.name),
        ));
    }
    repo.remove_category(id)
}
fn grade(repo: &impl Curriculum, a: &Actor, id: &GradeId) -> Result<Grade> {
    let v = repo
        .grades()?
        .into_iter()
        .find(|v| v.id == *id)
        .ok_or(Error::Forbidden)?;
    a.require_staff(&v.school_id)?;
    Ok(v)
}
pub fn level(repo: &impl Curriculum, a: &Actor, q: LevelInput, at: Instant) -> Result<Grade> {
    require(a, "SCHOOL_CONFIGURE")?;
    a.require_staff(&q.school_id)?;
    let old = repo.grades()?.into_iter().find(|r| r.id == q.id);
    let v = q.prepare(old, at)?;
    repo.save_level(&v)?;
    Ok(v)
}
pub fn save_level(repo: &impl Curriculum, a: &Actor, v: Grade) -> Result<Grade> {
    require(a, "SCHOOL_CONFIGURE")?;
    a.require_staff(&v.school_id)?;
    let old = repo.grades()?.into_iter().find(|g| g.id == v.id);
    if v.report_settings
        != old
            .as_ref()
            .map_or(&[][..], |g| g.report_settings.as_slice())
    {
        return Err(denied(
            "REPORT_CONFIGURATION_COMMAND_REQUIRED",
            "Use the report configuration command",
        ));
    }
    if v.grading_policies
        != old
            .as_ref()
            .map_or(&[][..], |g| g.grading_policies.as_slice())
    {
        return Err(denied(
            "GRADING_COMMAND_REQUIRED",
            "Use the grading configuration command",
        ));
    }
    let q = LevelInput {
        id: v.id,
        school_id: v.school_id,
        name: v.name,
        short_name: v.short_name,
        order: v.order,
        cycle: v.cycle,
        created_at: Some(v.created_at),
    };
    let row = q.prepare(old, v.created_at)?;
    repo.save_level(&row)?;
    Ok(row)
}
pub fn drop_grade(repo: &impl Curriculum, a: &Actor, id: &str) -> Result<()> {
    require(a, "SCHOOL_CONFIGURE")?;
    let g = grade(repo, a, &GradeId::new(id)?)?;
    if repo.level_in_use(&g.id)? {
        return Err(denied(
            "GRADE_LEVEL_HAS_SUBJECTS",
            "Remove subjects before deleting their grade level",
        ));
    }
    repo.delete_level(&g.id)
}
fn class_change(repo: &impl Curriculum, a: &Actor, row: &Class) -> Result<()> {
    a.require_staff(&row.school_id)?;
    year(repo, a, &row.academic_year_id)?;
    allow(a.class_access("SCHOOL_CONFIGURE", row))?;
    if let Some(id) = &row.homeroom_staff_id {
        allow(
            repo.staff(id)?
                .is_some_and(|s| s.school_id == row.school_id),
        )?
    }
    if let Some(cap) = row.capacity
        && cap < repo.occupancy(&row.id)?
    {
        return Err(Error::Conflict(
            "CLASS_GROUP_CAPACITY_BELOW_ENROLLMENTS",
            format!(
                "Class group {} capacity cannot be below current active enrollment count",
                row.id
            ),
        ));
    }
    Ok(())
}
pub fn create_class(
    repo: &impl Curriculum,
    a: &Actor,
    q: CreateClass,
    at: Instant,
) -> Result<Class> {
    a.require_staff(&q.school_id)?;
    let grade = grade(repo, a, &q.grade_level_id)?;
    let old = repo.classes()?.into_iter().find(|v| v.id == q.id);
    let v = q.prepare(old.as_ref(), &grade, at)?;
    class_change(repo, a, &v)?;
    if let Some(prior) = &old {
        allow(a.class_access("SCHOOL_CONFIGURE", prior))?;
        if (prior.academic_year_id != v.academic_year_id
            || prior.grade_level_id != v.grade_level_id)
            && !repo.offerings(&v.id)?.is_empty()
        {
            return Err(denied(
                "CLASS_GROUP_CURRICULUM_PLACEMENT_IMMUTABLE",
                "A class with subject offerings cannot move to another grade or academic year",
            ));
        }
    }
    repo.write_class(&v)?;
    let subjects = repo.program(Some(&v.academic_year_id))?.subjects;
    for s in subjects.into_iter().filter(|s| {
        s.grade_level_id == v.grade_level_id && s.academic_year_id == v.academic_year_id
    }) {
        offerings::mirror(repo, a, &v, &s, None, at)?;
    }
    if old.is_some_and(|p| p.grade_level_id != v.grade_level_id) {
        for p in repo
            .class_placements(&v.id)?
            .into_iter()
            .filter(Enrollment::active)
        {
            crate::finance::student_changed(
                repo,
                a,
                &p.student_id,
                &v.academic_year_id,
                "class_grade_changed",
                at,
            )?
        }
    }
    Ok(v)
}
pub fn update_class(repo: &impl Curriculum, a: &Actor, q: EditClass) -> Result<Class> {
    let old = repo.class(&q.class_group_id)?;
    let v = q.apply(old)?;
    class_change(repo, a, &v)?;
    repo.write_class(&v)?;
    Ok(v)
}
pub fn remove_class(repo: &impl Curriculum, a: &Actor, id: &ClassId) -> Result<()> {
    let row = repo.class(id)?;
    year(repo, a, &row.academic_year_id)?;
    allow(a.class_access("SCHOOL_CONFIGURE", &row))?;
    if repo.class_in_use(id)? {
        return Err(Error::Conflict(
            "CLASS_GROUP_HAS_DEPENDENCIES",
            format!("Cannot delete class group {id}: dependent records still exist"),
        ));
    }
    repo.delete_class(id)
}
const MANAGE: &str = "ACADEMIC_PROGRAM_MANAGE";
fn check_subject(repo: &impl Curriculum, a: &Actor, s: &Subject) -> Result<Grade> {
    a.require_staff(&s.school_id)?;
    year(repo, a, &s.academic_year_id)?;
    allow(a.grade_access(MANAGE, &s.grade_level_id, &s.academic_year_id))?;
    grade(repo, a, &s.grade_level_id)
}
fn check_labels(repo: &impl Curriculum, s: &Subject, old: Option<&Subject>) -> Result<()> {
    allow(
        repo.categories()?
            .iter()
            .any(|c| c.school_id == s.school_id && c.id == s.category_id),
    )?;
    if let Some(d) = &s.discipline_id {
        let label = repo
            .labels(intake::LabelKind::Discipline, Some(d))?
            .pop()
            .filter(|c| c.school_id == s.school_id)
            .ok_or(Error::Forbidden)?;
        if !label.is_active && old.and_then(|v| v.discipline_id.as_ref()) != Some(d) {
            return Err(denied(
                "DISCIPLINE_INACTIVE",
                "Select an active academic discipline",
            ));
        }
    }
    if let Some(id) = &s.report_module_id {
        allow(repo.any_module(id)?.is_some_and(|m| {
            m.school_id == s.school_id
                && m.grade_level_id == s.grade_level_id
                && m.academic_year_id == s.academic_year_id
        }))?
    }
    Ok(())
}
fn reports(repo: &impl Curriculum, mut grade: Grade, y: &YearId) -> Result<()> {
    grade.revise_settings(grade.settings(y))?;
    repo.update_grade(&grade)?;
    repo.invalidate_drafts(&grade.id, y)
}
pub fn subject(
    repo: &impl Curriculum,
    a: &Actor,
    q: SubjectInput,
    edit: bool,
    at: Instant,
) -> Result<Subject> {
    a.require_staff(&a.profile().school_id)?;
    let missing = Error::Invalid("Invalid subject command");
    let id = if edit {
        if q.id.is_some() || q.academic_year_id.is_some() || q.grade_level_id.is_some() {
            return Err(missing);
        }
        q.subject_id.as_ref()
    } else {
        if q.subject_id.is_some()
            || q.grade_level_id.is_none()
            || q.academic_year_id.is_none()
            || q.name.is_none()
            || q.category_id.is_none()
        {
            return Err(missing);
        }
        q.id.as_ref()
    }
    .ok_or(missing)?;
    let previous = repo.subject_row(id)?;
    let old = previous.as_ref();
    if edit && old.is_none() {
        return Err(Error::Forbidden);
    }
    let s = q.prepare(&a.profile().school_id, old, at)?;
    let grade = check_subject(repo, a, &s)?;
    let year = &s.academic_year_id;
    let moved = old.and_then(|v| v.report_module_id.as_ref()) != s.report_module_id.as_ref()
        || old.map_or(0, |v| v.report_order) != s.report_order;
    if (q.expected_report_configuration_revision.is_some()
        || moved && (old.is_some() || s.report_module_id.is_some()))
        && q.expected_report_configuration_revision != Some(grade.settings(year).revision)
    {
        return Err(denied(
            "REPORT_CONFIGURATION_REVISION_CONFLICT",
            "Reload subjects and modules before saving",
        ));
    }
    if moved {
        allow(a.grade_access("REPORT_CARD_CONFIGURE", &s.grade_level_id, year))?
    }
    check_labels(repo, &s, old)?;
    let policy = old.is_some_and(|v| v.is_optional != s.is_optional);
    let existing = repo.subject_offerings(&s.id)?;
    if policy {
        for row in &existing {
            row.check_roster(
                q.expected_participation_revisions
                    .get(row.id.as_str())
                    .copied(),
            )?
        }
    }
    repo.save_curriculum_subject(&s)?;
    for mut row in existing {
        let class = repo.class(&row.class_group_id)?;
        allow(a.offering_access(MANAGE, &class, &row, None))?;
        q.apply_workload(&mut row.workload)?;
        if policy {
            row.advance_roster()?
        }
        repo.store_offering(&row)?;
        if policy && row.is_offered && !s.is_optional {
            offerings::required(repo, &class, &row, at)?
        }
    }
    for class in repo
        .classes()?
        .iter()
        .filter(|c| c.grade_level_id == s.grade_level_id && c.academic_year_id == *year)
    {
        let provided = if old.is_none() {
            q.class_subject_ids_by_class_group_id.get(class.id.as_str())
        } else {
            None
        };
        offerings::mirror(repo, a, class, &s, provided, at)?;
    }
    if s.affects_results(old) {
        reports(repo, grade, year)?
    }
    Ok(s)
}
pub fn remove_subject(repo: &impl Curriculum, a: &Actor, id: &AcademicSubjectId) -> Result<()> {
    let s = repo.subject_row(id)?.ok_or(Error::Forbidden)?;
    let grade = check_subject(repo, a, &s)?;
    for row in repo.subject_offerings(id)? {
        let c = repo.class(&row.class_group_id)?;
        allow(a.offering_access(MANAGE, &c, &row, None))?;
        if repo.offering_in_use(&row.id)? {
            return Err(denied(
                "CLASS_SUBJECT_HAS_DEPENDENCIES",
                "A class subject with teaching, assessment or curriculum records cannot be deleted",
            ));
        }
        repo.delete_offering(&row.id)?
    }
    for ch in repo.matters(from_ref(id))? {
        repo.remove_chapter(&ch.id)?
    }
    repo.delete_subject(id)?;
    reports(repo, grade, &s.academic_year_id)
}
pub struct Workspace {
    pub rows: Vec<ClassSubject>,
    pub subjects: Vec<Subject>,
    pub matters: Vec<logbook::Matter>,
    pub categories: HashMap<String, String>,
    pub staff: Vec<staff::Assignment>,
    pub members: Vec<StaffMember>,
    pub teachers: Vec<teaching::Teacher>,
    pub assignments: Vec<teaching::Assignment>,
}
pub fn workspace(repo: &impl Curriculum, session: &Session, id: &ClassId) -> Result<Workspace> {
    let a = &session.actor;
    a.require_staff(&a.profile().school_id)?;
    let program = crate::teaching::program(repo, session)?;
    let rows = program
        .offerings
        .into_iter()
        .filter(|v| &v.class_group_id == id)
        .collect::<Vec<_>>();
    let subjects = program
        .subjects
        .into_iter()
        .filter(|s| rows.iter().any(|v| v.subject_id == s.id))
        .collect::<Vec<_>>();
    let ids = subjects.iter().map(|s| s.id.clone()).collect::<Vec<_>>();
    let matters = repo.matters(&ids)?;
    let categories = if ids.is_empty() || !a.school_grant("ACADEMIC_CATALOG_READ") {
        HashMap::new()
    } else {
        repo.category_names()?
    };
    let includes = |key: &OfferingId| rows.iter().any(|v| key == &v.id);
    let mut staff = crate::staff::assignments(repo, a)?;
    staff.retain(|v| v.class_subject_id.as_ref().is_some_and(includes));
    let mut members = crate::staff::members(repo, a)?;
    members.retain(|v| staff.iter().any(|r| r.staff_id == v.id));
    let mut assignments = vec![];
    let mut teachers = vec![];
    if a.school_grant("STAFF_READ") || a.school_grant("ACCESS_CONTROL_READ") {
        assignments = crate::teaching::assignments(repo, session)?;
        assignments.retain(|r|matches!(&r.teaching,teaching::Teaching::Subject{class_subject_id} if includes(class_subject_id)));
        teachers = crate::teaching::teachers(repo, session)?;
        teachers.retain(|v| assignments.iter().any(|r| v.id == r.teacher_id));
    }
    Ok(Workspace {
        rows,
        subjects,
        matters,
        categories,
        staff,
        members,
        teachers,
        assignments,
    })
}
