use super::*;

pub fn absences(repo: &impl Scheduling, a: &Actor) -> Result<Vec<Absence>> {
    school(a, &["STAFF_READ", "ACCESS_CONTROL_READ"])?;
    repo.absences()
}
pub fn absence(repo: &impl Scheduling, a: &Actor, mut row: Absence) -> Result<Absence> {
    a.access_control(true)?;
    if !repo
        .teachers(Some(&row.teacher_id))?
        .iter()
        .any(|t| t.id == row.teacher_id && t.school_id == a.profile().school_id)
    {
        return Err(Error::Conflict(
            "TEACHER_NOT_FOUND",
            format!("Teacher {} not found", row.teacher_id),
        ));
    }
    let year = repo
        .school_years()?
        .into_iter()
        .find(|v| v.id == row.academic_year_id && v.school_id == a.profile().school_id)
        .ok_or_else(|| {
            Error::Conflict(
                "ACADEMIC_YEAR_NOT_FOUND",
                "Academic year not found in school".into(),
            )
        })?;
    row.validate(&year)?;
    repo.save_absence(&row)?;
    Ok(row)
}
pub fn delete_absence(repo: &impl Scheduling, a: &Actor, id: &str) -> Result<()> {
    a.access_control(true)?;
    repo.absence(id)?.ok_or(Error::Missing)?;
    repo.drop_absence(id)
}
pub fn resources(repo: &impl Scheduling, a: &Actor) -> Result<Vec<Resource>> {
    school(a, &["RESOURCE_READ"])?;
    repo.resources()
}
pub fn resource(repo: &impl Scheduling, a: &Actor, mut row: Resource) -> Result<Resource> {
    school(a, &["RESOURCE_CONFIGURE"])?;
    a.require_staff(&row.school_id)?;
    row.clean()?;
    repo.save_resource(&row)?;
    Ok(row)
}
pub fn delete_resource(repo: &impl Scheduling, a: &Actor, id: &str) -> Result<()> {
    school(a, &["RESOURCE_CONFIGURE"])?;
    repo.resource(id)?.ok_or(Error::Missing)?;
    if repo.allocations()?.iter().any(|v| v.resource_id == id) {
        return Err(Error::Conflict(
            "RESOURCE_HAS_DEPENDENCIES",
            format!("Cannot delete resource {id}: dependent records still exist"),
        ));
    }
    repo.drop_resource(id)
}
struct Placement {
    group: Class,
    offering: Option<teaching::ClassSubject>,
    assessment: Option<Sheet>,
    lesson: Option<LessonSession>,
}
impl Placement {
    fn load(repo: &impl Scheduling, v: &Allocation) -> Result<Self> {
        let assessment = match &v.assessment_id {
            Some(id) => Some(repo.assessment(id)?.ok_or(Error::Forbidden)?),
            None => None,
        };
        let lesson = match v
            .lesson_session_id
            .as_ref()
            .or_else(|| assessment.as_ref()?.lesson_session_id.as_ref())
        {
            Some(id) => Some(repo.scheduled_lesson(id)?.ok_or(Error::Forbidden)?),
            None => None,
        };
        let class = v
            .class_group_id
            .as_ref()
            .or_else(|| assessment.as_ref().map(|s| &s.class_group_id))
            .or_else(|| lesson.as_ref().map(|l| &l.class_group_id))
            .ok_or(Error::Forbidden)?;
        let group = repo.class(class)?;
        if lesson
            .as_ref()
            .is_some_and(|l| l.class_group_id != group.id || l.school_id != group.school_id)
        {
            return Err(Error::Forbidden);
        }
        let offering = match assessment
            .as_ref()
            .map(|s| &s.class_subject_id)
            .or_else(|| lesson.as_ref().map(|l| &l.class_subject_id))
        {
            Some(id) => Some(
                repo.offering_row(id)?
                    .filter(|o| o.class_group_id == group.id)
                    .ok_or(Error::Forbidden)?,
            ),
            None => None,
        };
        Ok(Self {
            group,
            assessment,
            lesson,
            offering,
        })
    }
    fn reservation(&self) -> Reservation {
        let session = self.lesson.as_ref().map(|l| (l.starts_at, l.ends_at));
        let interval = match &self.assessment {
            Some(s) if s.kind == Category::Homework => None,
            Some(s) => s.starts_at.zip(s.ends_at).or(session),
            None => session,
        };
        Reservation {
            class: self.group.id.clone(),
            interval,
        }
    }
    fn allowed(&self, a: &Actor, write: bool) -> bool {
        let perm = if write {
            "RESOURCE_ASSIGNMENT_MANAGE"
        } else {
            "RESOURCE_ASSIGNMENT_READ"
        };
        match (&self.offering, &self.assessment) {
            (Some(o), Some(s)) => a.assessment_access(perm, &self.group, o, Some(s)),
            (Some(o), None) => {
                a.offering_access(perm, &self.group, o, self.lesson.as_ref().map(|l| &l.id))
            }
            _ => a.class_access(perm, &self.group),
        }
    }
}
pub fn allocations(repo: &impl Scheduling, a: &Actor) -> Result<Vec<Allocation>> {
    a.require_staff(&a.profile().school_id)?;
    let mut rows = vec![];
    for row in repo.allocations()? {
        if Placement::load(repo, &row)?.allowed(a, false) {
            rows.push(row)
        }
    }
    Ok(rows)
}
pub fn allocate(repo: &impl Scheduling, a: &Actor, row: Allocation) -> Result<Allocation> {
    a.require_staff(&a.profile().school_id)?;
    row.validate()?;
    let resource = repo.resource(&row.resource_id)?.ok_or(Error::Forbidden)?;
    let p = Placement::load(repo, &row)?;
    if resource.school_id != p.group.school_id || !p.allowed(a, true) {
        return Err(Error::Forbidden);
    }
    if let Some(old) = repo.resource_assignment(&row.id)?
        && !Placement::load(repo, &old)?.allowed(a, true)
    {
        return Err(Error::Forbidden);
    }
    for other in repo
        .allocations()?
        .into_iter()
        .filter(|v| v.id != row.id && v.resource_id == row.resource_id)
    {
        row.check(
            &other,
            &p.reservation(),
            &Placement::load(repo, &other)?.reservation(),
        )?;
    }
    repo.save_resource_assignment(&row)?;
    Ok(row)
}
pub fn delete_allocation(repo: &impl Scheduling, a: &Actor, id: &str) -> Result<()> {
    a.require_staff(&a.profile().school_id)?;
    let old = repo.resource_assignment(id)?.ok_or(Error::Missing)?;
    if !Placement::load(repo, &old)?.allowed(a, true) {
        return Err(Error::Forbidden);
    }
    repo.drop_resource_assignment(id)
}
