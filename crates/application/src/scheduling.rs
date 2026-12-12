use crate::{
    Session,
    calendar::{self, For},
    curriculum::{self, Curriculum},
    school_life::SchoolLife,
};
use edaya_authorization::Actor;
use edaya_domain::{
    assessments::{Category, Sheet},
    calendar::{Dates, LessonSession, Status},
    scheduling::*,
    *,
};

pub trait Scheduling: Curriculum + SchoolLife {
    fn lessons_between(&self, start: Instant, end: Instant) -> Result<Vec<LessonSession>>;
    fn assessments_between(&self, start: Instant, end: Instant) -> Result<Vec<Sheet>>;
    fn protected_sessions(&self, ids: &[LessonId]) -> Result<Vec<LessonId>>;
    fn discard_generated(&self, ids: &[LessonId]) -> Result<()>;
    fn schedules(&self) -> Result<Vec<Schedule>>;
    fn schedule(&self, id: &str) -> Result<Option<Schedule>>;
    fn save_schedule(&self, v: &Schedule) -> Result<()>;
    fn drop_schedule(&self, id: &str) -> Result<()>;

    fn resources(&self) -> Result<Vec<Resource>>;
    fn resource(&self, id: &str) -> Result<Option<Resource>>;
    fn save_resource(&self, v: &Resource) -> Result<()>;
    fn drop_resource(&self, id: &str) -> Result<()>;

    fn allocations(&self) -> Result<Vec<Allocation>>;
    fn resource_assignment(&self, id: &str) -> Result<Option<Allocation>>;
    fn save_resource_assignment(&self, v: &Allocation) -> Result<()>;
    fn drop_resource_assignment(&self, id: &str) -> Result<()>;

    fn absences(&self) -> Result<Vec<Absence>>;
    fn absence(&self, id: &str) -> Result<Option<Absence>>;
    fn save_absence(&self, v: &Absence) -> Result<()>;
    fn drop_absence(&self, id: &str) -> Result<()>;
    fn scheduled_lesson(&self, id: &LessonId) -> Result<Option<LessonSession>>;
    fn insert_session(&self, row: &LessonSession) -> Result<()>;
}

fn school(a: &Actor, p: &[&str]) -> Result<()> {
    a.require_staff(&a.profile().school_id)?;
    if p.iter().any(|s| a.school_grant(s)) {
        Ok(())
    } else {
        Err(Error::Forbidden)
    }
}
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
fn can_read(a: &Actor, c: &Class, o: &teaching::ClassSubject) -> bool {
    [
        "TIMETABLE_READ",
        "TIMETABLE_MANAGE",
        "GRADE_MANAGE",
        "ATTENDANCE_RECORD",
        "CLASS_LOGBOOK_MANAGE",
        "DISCIPLINE_CREATE",
    ]
    .iter()
    .any(|key| a.offering_access(key, c, o, None))
}
fn manage(
    repo: &impl Scheduling,
    a: &Actor,
    row: &Schedule,
) -> Result<(Class, teaching::ClassSubject)> {
    a.require_staff(&row.school_id)?;
    let c = repo.class(&row.class_group_id)?;
    let o = repo
        .offering_row(&row.class_subject_id)?
        .filter(|o| o.class_group_id == c.id)
        .ok_or(Error::Forbidden)?;
    if !a.offering_access("TIMETABLE_MANAGE", &c, &o, None) {
        return Err(Error::Forbidden);
    }
    Ok((c, o))
}
pub fn schedules(repo: &impl Scheduling, a: &Actor) -> Result<Vec<Schedule>> {
    if !matches!(a.profile().kind, Kind::Staff | Kind::Teacher) {
        return Err(Error::Forbidden);
    }
    let groups = repo.classes()?;
    let offerings = repo.program(a.year())?.offerings;
    Ok(repo
        .schedules()?
        .into_iter()
        .filter(|v| {
            v.school_id == a.profile().school_id
                && groups
                    .iter()
                    .find(|c| c.id == v.class_group_id)
                    .is_some_and(|c| {
                        offerings
                            .iter()
                            .find(|o| o.id == v.class_subject_id)
                            .is_some_and(|o| can_read(a, c, o))
                    })
        })
        .collect())
}
pub fn save(
    repo: &impl Scheduling,
    a: &Actor,
    mut row: Schedule,
    expand: bool,
    now: Instant,
) -> Result<Schedule> {
    row.clean()?;
    manage(repo, a, &row)?;
    if let Some(old) = repo.schedule(&row.id)? {
        manage(repo, a, &old)?;
    }
    repo.save_schedule(&row)?;
    if expand {
        materialize(repo, a, &row.id, now)?;
    }
    Ok(row)
}
pub fn delete_schedule(repo: &impl Scheduling, a: &Actor, id: &str) -> Result<()> {
    let row = repo.schedule(id)?.ok_or(Error::Missing)?;
    manage(repo, a, &row)?;
    repo.drop_schedule(id)
}
pub fn materialize(
    repo: &impl Scheduling,
    a: &Actor,
    id: &str,
    now: Instant,
) -> Result<Vec<LessonSession>> {
    let row = repo.schedule(id)?.ok_or(Error::Forbidden)?;
    let (group, offering) = manage(repo, a, &row)?;
    if !offering.is_offered {
        return Ok(vec![]);
    }
    let year = repo
        .school_years()?
        .into_iter()
        .find(|y| y.id == group.academic_year_id && y.school_id == group.school_id)
        .ok_or(Error::Forbidden)?;
    let label = repo
        .subject_row(&offering.subject_id)?
        .map(|v| v.name)
        .unwrap_or_else(|| row.title.clone());
    let school = repo.school_info()?;
    let events = repo.calendar_events(Some(&year.id))?;
    let assignments = repo.assignments(None, Some(&year.id))?;
    let mut result = vec![];
    for day in row.days(&year, &group, &events)? {
        let mut v = row.occurrence(day, &label, &assignments, now)?;
        let old = repo.scheduled_lesson(&v.id)?;
        if let Some(original) = &old {
            if original.schedule_id.as_ref() != Some(&row.id) || original.class_group_id != group.id
            {
                return Err(Error::Forbidden);
            }
            if original.status == Status::Cancelled {
                continue;
            }
        }
        if school.enforce_schedule_conflicts {
            let mut class_check = v.clone();
            class_check.timetable_teacher_ids.clear();
            if repo.conflict(&class_check)? {
                return Err(Error::Conflict(
                    "SCHEDULE_CONFLICT",
                    "Occurrence has a class group conflict".into(),
                ));
            }
        }
        if let Some(old) = old {
            if old.is_exception || old.status != Status::Pending {
                continue;
            }
            v.created_at = old.created_at;
            v.session_note = old.session_note;
            repo.save_session(&v, None)?;
        } else {
            repo.insert_session(&v)?;
        }
        result.push(v);
    }
    Ok(result)
}

pub struct Workspace {
    pub base: curriculum::Workspace,
    pub events: Vec<home::Event>,
    pub lessons: Vec<LessonSession>,
    pub allocations: Vec<Allocation>,
    pub resources: Vec<Resource>,
    pub schedules: Vec<Schedule>,
    pub calendar: Vec<school_life::CalendarEntry>,
    pub homework: Vec<Sheet>,
}
fn optional<T: Default>(out: Result<T>) -> Result<T> {
    match out {
        Err(Error::Forbidden) => Ok(T::default()),
        other => other,
    }
}
pub fn workspace(repo: &impl Scheduling, s: &Session, q: Query, now: Instant) -> Result<Workspace> {
    let a = &s.actor;
    let id = &q.class_group_id;
    let c = repo.class(id)?;
    a.require_staff(&c.school_id)?;
    if a.year() != Some(&q.academic_year_id)
        || q.academic_year_id != c.academic_year_id
        || !a.class_visible(&c)
    {
        return Err(Error::Forbidden);
    }
    let dates = Dates {
        start_date: q.start_date,
        end_date: q.end_date,
    };
    let events = calendar::timetable(repo, s, For::Class(id), dates, now)?;
    let lesson_ids: Vec<_> = events
        .iter()
        .filter_map(|v| v.lesson_session_id.clone())
        .collect();
    let assessment_ids: Vec<_> = events
        .iter()
        .filter_map(|v| v.assessment_id.as_ref())
        .collect();
    let lessons = repo.sessions(
        &calendar::LessonScope {
            classes: vec![],
            subjects: vec![],
            lessons: lesson_ids.clone(),
        },
        None,
    )?;
    let mut base = curriculum::workspace(repo, s, id)?;
    let matches =
        |class: &Option<ClassId>, lesson: &Option<LessonId>, assessment: &Option<String>| {
            class.as_ref() == Some(id)
                || lesson.as_ref().is_some_and(|v| lesson_ids.contains(v))
                || assessment
                    .as_ref()
                    .is_some_and(|v| assessment_ids.contains(&v))
        };
    base.staff = crate::staff::assignments(repo, a)?
        .into_iter()
        .filter(|r| {
            matches(&r.class_group_id, &r.lesson_session_id, &r.assessment_id)
                || r.class_subject_id
                    .as_ref()
                    .is_some_and(|k| base.rows.iter().any(|v| v.id == *k))
        })
        .collect();
    base.members = crate::staff::members(repo, a)?
        .into_iter()
        .filter(|m| base.staff.iter().any(|v| v.staff_id == m.id))
        .collect();
    let allocations: Vec<_> = optional(allocations(repo, a))?
        .into_iter()
        .filter(|r| matches(&r.class_group_id, &r.lesson_session_id, &r.assessment_id))
        .collect();
    let resources = optional(resources(repo, a))?
        .into_iter()
        .filter(|r| allocations.iter().any(|v| v.resource_id == r.id))
        .collect();
    let schedules = optional(schedules(repo, a))?
        .into_iter()
        .filter(|v| v.class_group_id == *id)
        .collect();
    let calendar = optional(crate::school_life::calendar(repo, a))?
        .into_iter()
        .filter(|v| v.academic_year_id == q.academic_year_id)
        .collect();
    let homework = optional(crate::assessments::sheets(repo, a))?
        .into_iter()
        .filter(|v| {
            v.class_group_id == *id
                && v.kind == Category::Homework
                && q.period_id.as_ref().is_none_or(|p| *p == v.period_id)
        })
        .collect();
    Ok(Workspace {
        base,
        events,
        lessons,
        allocations,
        resources,
        schedules,
        calendar,
        homework,
    })
}
pub fn space(repo: &impl Scheduling, a: &Actor, q: Query) -> Result<Vec<planning::Cell>> {
    let c = repo.class(&q.class_group_id)?;
    if !a.class_access("TIMETABLE_READ", &c)
        || c.academic_year_id != q.academic_year_id
        || a.year().is_some_and(|v| *v != c.academic_year_id)
    {
        return Err(Error::Forbidden);
    }
    let year = repo
        .school_years()?
        .into_iter()
        .find(|y| y.id == c.academic_year_id)
        .ok_or_else(planning::unknown)?;
    let range = Dates {
        start_date: q.start_date,
        end_date: q.end_date,
    };
    planning::validate(&year, range, &c)?;
    planning::Grid::build(
        repo.definitions()?,
        repo.calendar_events(Some(&year.id))?,
        &year,
        true,
    )
    .cells(Some(&c), range)
}

pub fn generate(
    repo: &impl Scheduling,
    a: &Actor,
    q: planning::Generate,
    at: Instant,
) -> Result<planning::Timetable> {
    let school = repo.school_info()?;
    a.require_staff(&school.id)?;
    let settings = q.settings(&school)?;
    let year = repo
        .school_years()?
        .into_iter()
        .find(|v| v.id == q.academic_year_id && v.school_id == school.id)
        .ok_or_else(|| {
            if q.class_group_id.is_some() {
                planning::unknown()
            } else {
                Error::Conflict(
                    "ACADEMIC_YEAR_NOT_FOUND",
                    "Academic year was not found".into(),
                )
            }
        })?;
    let mut groups = repo.classes()?;
    if let Some(id) = &q.class_group_id {
        groups.retain(|c| c.id == *id);
        if groups.is_empty() {
            return Err(planning::unknown());
        }
    } else {
        groups.retain(|c| c.academic_year_id == year.id);
        if let Some(ids) = &q.class_group_ids {
            if ids.is_empty() || ids.iter().any(|id| !groups.iter().any(|c| c.id == *id)) {
                return Err(planning::unknown());
            }
            groups.retain(|c| ids.contains(&c.id))
        }
        groups.sort_by(|a, b| {
            (a.grade_order, &a.name, a.id.as_str()).cmp(&(b.grade_order, &b.name, b.id.as_str()))
        });
    }
    for c in &groups {
        planning::validate(&year, q.dates(), c)?;
        if !a.class_access("TIMETABLE_MANAGE", c)
            || a.year().is_some_and(|y| *y != c.academic_year_id)
        {
            return Err(Error::Forbidden);
        }
    }
    let grid = planning::Grid::build(
        repo.definitions()?,
        repo.calendar_events(Some(&year.id))?,
        &year,
        settings.exclude_breaks,
    );
    let (start, end) = q.dates().utc()?;
    let mut lessons = repo.lessons_between(start, end)?;
    let mut candidates: Vec<_> = lessons
        .iter()
        .filter(|v| {
            v.school_id == school.id
                && groups.iter().any(|c| c.id == v.class_group_id)
                && v.timetable_generated
                && v.status == Status::Pending
                && !v.is_exception
                && v.session_note.as_deref().is_none_or(str::is_empty)
        })
        .map(|v| v.id.clone())
        .collect();
    if !candidates.is_empty() {
        let protected = repo.protected_sessions(&candidates)?;
        candidates.retain(|id| !protected.contains(id));
        lessons.retain(|v| !candidates.contains(&v.id))
    }
    let model = planning::Input {
        grid,
        settings,
        command: q,
        groups,
        program: repo.program(Some(&year.id))?,
        assignments: repo.assignments(None, None)?,
        teachers: repo.teachers(None)?,
        absences: repo.absences()?,
        lessons,
        assessments: repo.assessments_between(start, end)?,
    };
    let result = model.plan(at, || repo.generate_id())?;
    if !candidates.is_empty() {
        repo.discard_generated(&candidates)?
    }
    for class in &result.class_groups {
        for row in &class.sessions {
            repo.insert_session(row)?
        }
    }
    Ok(result)
}
