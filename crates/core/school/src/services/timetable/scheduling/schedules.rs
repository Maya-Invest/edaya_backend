use super::*;
use crate::ports::timetable::GenerationInputs;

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
/// Stop a weekly lesson. Its coming lessons go with it, except those that
/// already hold a note, a roll, marks or other work. Past lessons stay.
pub fn delete_schedule(
    repo: &(impl Scheduling + GenerationInputs),
    a: &Actor,
    id: &str,
    now: Instant,
) -> Result<()> {
    let row = repo.schedule(id)?.ok_or(Error::Missing)?;
    manage(repo, a, &row)?;
    let mut coming: Vec<_> = repo
        .upcoming_lessons(&row, now)?
        .into_iter()
        .filter(|v| v.session_note.as_deref().is_none_or(str::is_empty))
        .map(|v| v.id)
        .collect();
    if !coming.is_empty() {
        let kept = repo.protected_sessions(&coming)?;
        coming.retain(|id| !kept.contains(id));
        repo.drop_lessons(&coming)?;
    }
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
        if school.enforce_schedule_conflicts && repo.conflict(&v)? {
            return Err(Error::Conflict(
                "SCHEDULE_CONFLICT",
                "The class or its teacher already has a lesson at that time".into(),
            ));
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
