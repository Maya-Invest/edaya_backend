use crate::{
    people::Registry,
    records::{self, YearScopes},
};
use edaya_authorization::Actor;
use edaya_domain::{school_life::*, *};

pub trait SchoolLife: Registry {
    fn calendar_events(&self, year: Option<&YearId>) -> Result<Vec<CalendarEntry>>;
    fn calendar_event(&self, id: &str) -> Result<Option<CalendarEntry>>;
    fn put_event(&self, event: &CalendarEntry) -> Result<()>;
    fn drop_event(&self, id: &str) -> Result<()>;
    fn notes_in(&self, scope: &YearScopes, student: Option<&StudentId>) -> Result<Vec<Note>>;
    fn health_in(&self, scope: &YearScopes) -> Result<Vec<Health>>;
    fn note(&self, id: &str) -> Result<Option<Note>>;
    fn put_note(&self, note: &Note) -> Result<()>;
    fn profile_for_student(&self, student: &StudentId) -> Result<Option<Health>>;
    fn health_by_id(&self, id: &str) -> Result<Option<Health>>;
    fn put_health(&self, profile: &Health) -> Result<()>;
}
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
fn scope(repo: &impl SchoolLife, actor: &Actor, key: &str) -> Result<YearScopes> {
    actor.require_staff(&actor.profile().school_id)?;
    let scopes = records::year_scopes(actor, &repo.school_years()?, &repo.classes()?, &[key])?;
    if scopes.is_empty() {
        return Err(Error::Forbidden);
    }
    Ok(scopes)
}
fn require(repo: &impl SchoolLife, actor: &Actor, id: &StudentId, key: &str) -> Result<()> {
    let rules = scope(repo, actor, key)?;
    if repo
        .registered_student(id)?
        .is_none_or(|s| s.school_id != actor.profile().school_id)
    {
        return Err(Error::Forbidden);
    }
    let history = repo.history(id)?;
    if !rules.iter().any(|(year, allowed)| {
        allowed.all
            || allowed.ids.contains(id)
            || history.iter().any(|e| {
                e.active()
                    && e.academic_year_id == *year
                    && allowed.classes.contains(&e.class_group_id)
            })
    }) {
        return Err(Error::Forbidden);
    }
    Ok(())
}
pub fn health(repo: &impl SchoolLife, actor: &Actor) -> Result<Vec<Health>> {
    let rows = repo.health_in(&scope(repo, actor, "STUDENT_HEALTH_READ")?)?;
    if rows
        .iter()
        .any(|r| r.school_id != actor.profile().school_id)
    {
        return Err(Error::Forbidden);
    }
    Ok(rows)
}
pub fn upsert(
    repo: &impl SchoolLife,
    actor: &Actor,
    input: WriteHealth,
    now: Instant,
) -> Result<Health> {
    require(repo, actor, &input.student_id, "STUDENT_HEALTH_UPDATE")?;
    let old = repo.profile_for_student(&input.student_id)?;
    let mut profile = Health {
        id: old
            .as_ref()
            .map(|h| h.id.clone())
            .or(input.id)
            .unwrap_or_else(|| repo.generate_id()),
        school_id: actor.profile().school_id.clone(),
        student_id: input.student_id,
        blood_type: input.blood_type,
        allergies: input.allergies,
        emergency_protocols: input.emergency_protocols,
        created_at: input
            .created_at
            .or_else(|| old.map(|h| h.created_at))
            .unwrap_or(now),
        updated_at: input.updated_at.unwrap_or(now),
    };
    profile.validate()?;
    if repo
        .health_by_id(&profile.id)?
        .is_some_and(|h| h.student_id != profile.student_id || h.school_id != profile.school_id)
    {
        return Err(Error::Forbidden);
    }
    repo.put_health(&profile)?;
    Ok(profile)
}
pub fn notes(
    repo: &impl SchoolLife,
    actor: &Actor,
    student: Option<&StudentId>,
) -> Result<Vec<Note>> {
    let mut rows = repo.notes_in(&scope(repo, actor, "STUDENT_NOTE_READ")?, student)?;
    rows.retain(|n| actor.note_access(n, false));
    Ok(rows)
}
pub fn with_authors(
    repo: &impl SchoolLife,
    actor: &Actor,
    q: NoteQuery,
) -> Result<(Vec<Note>, Vec<catalog::StaffMember>)> {
    let notes = notes(repo, actor, Some(&q.student_id))?;
    let mut members = if q.include_authors && !notes.is_empty() {
        crate::staff::members(repo, actor)?
    } else {
        vec![]
    };
    members
        .retain(|v| v.account_kind == "human" && notes.iter().any(|n| n.author_staff_id == v.id));
    Ok((notes, members))
}
pub fn create(
    repo: &impl SchoolLife,
    actor: &Actor,
    input: CreateNote,
    now: Instant,
) -> Result<Note> {
    require(repo, actor, &input.student_id, "STUDENT_READ")?;
    let mut row = input.create(actor.profile(), now)?;
    if let Some(old) = repo.note(&row.id)? {
        if old.student_id != row.student_id
            || old.author_staff_id != row.author_staff_id
            || !actor.note_access(&old, true)
        {
            return Err(Error::Forbidden);
        }
        row.created_at = old.created_at;
        row.updated_at = old.updated_at;
        if row != old {
            return Err(Error::Conflict(
                "COMMAND_REPLAY_CONFLICT",
                "Note identifier already exists".into(),
            ));
        }
    }
    save_note(repo, actor, row)
}
pub fn edit(repo: &impl SchoolLife, actor: &Actor, input: EditNote, now: Instant) -> Result<Note> {
    let row = repo.note(&input.note_id)?.ok_or(Error::Forbidden)?;
    require(repo, actor, &row.student_id, "STUDENT_NOTE_READ")?;
    if !actor.note_access(&row, false) || !actor.note_access(&row, true) {
        return Err(Error::Forbidden);
    }
    save_note(repo, actor, row.update(input, now)?)
}
fn save_note(repo: &impl SchoolLife, actor: &Actor, row: Note) -> Result<Note> {
    require(repo, actor, &row.student_id, "STUDENT_NOTE_MANAGE")?;
    if !actor.note_access(&row, true) {
        return Err(Error::Forbidden);
    }
    repo.put_note(&row)?;
    Ok(row)
}
