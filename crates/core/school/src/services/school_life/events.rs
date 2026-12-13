use super::*;

pub fn calendar(repo: &impl SchoolLife, actor: &Actor) -> Result<Vec<CalendarEntry>> {
    if !actor.calendar_reader() {
        return Err(Error::Forbidden);
    }
    let family = actor.profile().kind == Kind::Guardian;
    let year = actor.year().cloned();
    let year = if family && year.is_none() {
        Some(
            repo.school_years()?
                .into_iter()
                .find(|y| y.status == "published")
                .ok_or(Error::Forbidden)?
                .id,
        )
    } else {
        year
    };
    let placements = if family {
        repo.placements(actor.require_guardian()?)?
    } else {
        Vec::new()
    };
    let classes = repo
        .classes()?
        .into_iter()
        .filter(|c| {
            if family {
                placements.iter().any(|(row, _)| {
                    row.class_group_id == c.id
                        && row.academic_year_id == c.academic_year_id
                        && actor.require_child(&row.student_id).is_ok()
                })
            } else {
                actor.class_access("TIMETABLE_READ", c)
            }
        })
        .collect::<Vec<_>>();
    let mut rows = repo.calendar_events(year.as_ref())?;
    rows.retain(|r| {
        r.school_id == actor.profile().school_id
            && (actor.school_for_year("TIMETABLE_READ", &r.academic_year_id)
                || r.scope_kind == "school"
                    && (family
                        || actor.profile().grants.iter().any(|g| {
                            g.permission == "TIMETABLE_READ"
                                && g.academic_year_id
                                    .as_ref()
                                    .is_none_or(|y| y == &r.academic_year_id)
                        }))
                || classes.iter().any(|c| r.applies(c)))
    });
    Ok(rows)
}
pub fn save_event(
    repo: &impl SchoolLife,
    actor: &Actor,
    mut row: CalendarEntry,
) -> Result<CalendarEntry> {
    actor.school_calendar(&row)?;
    row.validate()?;
    if let Some(old) = repo.calendar_event(&row.id)? {
        actor.school_calendar(&old)?
    }
    let year = repo
        .school_years()?
        .into_iter()
        .find(|y| y.school_id == row.school_id && y.id == row.academic_year_id)
        .ok_or(Error::Forbidden)?;
    if row.start_date < year.start_date || row.end_date > year.end_date {
        return Err(Error::Conflict(
            "CALENDAR_EVENT_OUT_OF_YEAR",
            format!(
                "Calendar event {} must fit within academic year {}",
                row.id, year.id
            ),
        ));
    }
    match row.scope_kind.as_str() {
        "school" => {}
        "class_group" if repo.classes()?.iter().any(|c| row.applies(c)) => {}
        "grade_level"
            if repo.grades()?.iter().any(|g| {
                g.school_id == row.school_id && row.scope_id.as_deref() == Some(g.id.as_str())
            }) => {}
        _ => return Err(Error::Forbidden),
    }
    repo.put_event(&row)?;
    Ok(row)
}
pub fn delete_event(repo: &impl SchoolLife, actor: &Actor, id: &str) -> Result<()> {
    let row = repo.calendar_event(id)?.ok_or(Error::Missing)?;
    actor.school_calendar(&row)?;
    repo.drop_event(id)
}
