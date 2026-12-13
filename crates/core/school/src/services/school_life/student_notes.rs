use super::*;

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
        crate::services::people::staff::members(repo, actor)?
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
