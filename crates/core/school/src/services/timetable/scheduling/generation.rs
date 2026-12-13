use super::*;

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
        &crate::ports::timetable::LessonScope {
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
    base.staff = crate::services::people::staff::assignments(repo, a)?
        .into_iter()
        .filter(|r| {
            matches(&r.class_group_id, &r.lesson_session_id, &r.assessment_id)
                || r.class_subject_id
                    .as_ref()
                    .is_some_and(|k| base.rows.iter().any(|v| v.id == *k))
        })
        .collect();
    base.members = crate::services::people::staff::members(repo, a)?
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
    let calendar = optional(crate::services::school_life::calendar(repo, a))?
        .into_iter()
        .filter(|v| v.academic_year_id == q.academic_year_id)
        .collect();
    let homework = optional(crate::services::assessments::sheets(repo, a))?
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
