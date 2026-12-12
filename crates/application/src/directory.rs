use crate::records::{ENROLLMENT_ACCESS, YearScopes, year_scopes};
use crate::shell::{StaffCatalog, member};
use edaya_authorization::{Actor, StudentScope};
use edaya_domain::{directory::*, *};

pub struct Visibility {
    pub students: StudentScope,
    pub attendance: YearScopes,
    pub enrollments: YearScopes,
    pub guardians: StudentScope,
    pub grades: YearScopes,
    pub classes: Vec<ClassId>,
    pub year: YearId,
}
pub trait Directory: StaffCatalog {
    fn student_page(&self, query: &Query, scope: &Visibility) -> Result<Page>;
    fn class_members(&self, query: &Query, scope: &Visibility) -> Result<Vec<StudentId>>;
}

fn visibility(repo: &impl Directory, actor: &Actor, q: &Query) -> Result<Visibility> {
    q.validate()?;
    let staff = member(repo, actor, &actor.profile().actor_id)?;
    if staff.account_kind != "human" || !staff.is_active {
        return Err(Error::Forbidden);
    }
    let years = repo.school_years()?;
    let year = actor
        .year()
        .or_else(|| {
            years
                .iter()
                .find(|y| y.status == "published")
                .map(|y| &y.id)
        })
        .or_else(|| years.first().map(|y| &y.id))
        .ok_or(Error::Forbidden)?;
    let classes = repo.classes()?;
    let scope = |permission| actor.student_scope(permission, year, &classes);
    let has = |s: &StudentScope| s.all || !s.ids.is_empty() || !s.classes.is_empty();
    let students = scope("STUDENT_READ");
    let attendance = year_scopes(
        actor,
        &years,
        &classes,
        &["ATTENDANCE_READ", "ATTENDANCE_MANAGE", "ATTENDANCE_RECORD"],
    )?;
    let grades = year_scopes(actor, &years, &classes, &["GRADE_READ"])?;
    let enrollments = year_scopes(actor, &years, &classes, ENROLLMENT_ACCESS)?;
    if !has(&students)
        || q.sort == Sort::Attendance && attendance.is_empty()
        || q.sort == Sort::Average && grades.is_empty()
        || q.class_group_id.is_some() && enrollments.is_empty()
    {
        return Err(Error::Forbidden);
    }
    Ok(Visibility {
        students,
        enrollments,
        attendance,
        grades,
        guardians: scope("PARENT_READ"),
        classes: classes
            .iter()
            .filter(|c| actor.class_visible(c))
            .map(|c| c.id.clone())
            .collect(),
        year: year.clone(),
    })
}
pub fn page(repo: &impl Directory, actor: &Actor, q: Query) -> Result<Page> {
    let access = visibility(repo, actor, &q)?;
    repo.student_page(&q, &access)
}
pub fn members(repo: &impl Directory, actor: &Actor, mut q: Query) -> Result<Vec<StudentId>> {
    q.view = Some("class-roster".to_owned());
    let access = visibility(repo, actor, &q)?;
    repo.class_members(&q, &access)
}
