use super::*;

fn catalog_access(actor: &Actor) -> Result<()> {
    actor.require_staff(&actor.profile().school_id)?;
    if actor.school_grant(VALIDATE) {
        Ok(())
    } else {
        Err(Error::Forbidden)
    }
}
pub fn configure(
    repo: &impl Incidents,
    actor: &Actor,
    cmd: Configure,
    now: Instant,
) -> Result<DisciplinaryAction> {
    catalog_access(actor)?;
    let row = cmd.configure(actor.profile().school_id.clone(), now)?;
    repo.store_action(&row)?;
    Ok(row)
}
pub fn delete_action(repo: &impl Incidents, actor: &Actor, id: &str) -> Result<()> {
    catalog_access(actor)?;
    if !repo
        .action_catalog()?
        .iter()
        .any(|a| a.id == id && a.school_id == actor.profile().school_id)
    {
        return Err(Error::Forbidden);
    }
    if repo.action_in_use(id)? {
        return Err(Error::Forbidden);
    }
    repo.remove_action(id)
}
fn decision(
    repo: &impl Incidents,
    actor: &Actor,
    row: &Incident,
    previous: Option<Decision>,
    decision: Decision,
    now: Instant,
) -> Result<()> {
    let mut state = repo
        .incident_state(&row.id)?
        .unwrap_or_else(|| State::initial(row));
    state.append(
        actor.profile(),
        "staff_decision",
        Payload {
            previous: Some(previous),
            decision: Some(decision),
            ..Default::default()
        },
        now,
    )?;
    repo.save_incident_state(&state)
}
fn sanction(
    repo: &impl Incidents,
    actor: &Actor,
    row: &Incident,
    input: Sanction,
    now: Instant,
) -> Result<Applied> {
    student(repo, actor, row, &input.student_id, VALIDATE)?;
    if !repo
        .action_catalog()?
        .iter()
        .any(|a| a.id == input.disciplinary_action_id && a.school_id == row.school_id)
        || !repo
            .participants_of(std::slice::from_ref(&row.id))?
            .iter()
            .any(|l| l.student_id == input.student_id)
    {
        return Err(Error::Forbidden);
    }
    let applied = Applied {
        id: required(&input.id)?,
        school_id: row.school_id.clone(),
        incident_id: row.id.clone(),
        student_id: input.student_id,
        disciplinary_action_id: input.disciplinary_action_id,
        assigned_by_staff_id: actor.profile().actor_id.clone(),
        starts_at: input.starts_at,
        ends_at: input.ends_at,
        status: ActionStatus::Active,
        notes: note(input.notes)?,
        created_at: input.created_at.unwrap_or(now),
        updated_at: now,
    };
    if let Some(previous) = repo.applied_action(&applied.id)? {
        if previous.student_id == applied.student_id
            && previous.assigned_by_staff_id == applied.assigned_by_staff_id
            && previous.incident_id == applied.incident_id
            && previous.disciplinary_action_id == applied.disciplinary_action_id
            && previous.notes == applied.notes
            && previous.starts_at == applied.starts_at
            && previous.ends_at == applied.ends_at
        {
            return Ok(previous);
        }
        return Err(Error::Forbidden);
    }
    repo.store_applied(&applied)?;
    decision(
        repo,
        actor,
        row,
        None,
        Decision::Action(Box::new(applied.clone())),
        now,
    )?;
    Ok(applied)
}
pub fn assign(
    repo: &impl Incidents,
    actor: &Actor,
    input: Assign,
    now: Instant,
) -> Result<Applied> {
    let row = load(repo, actor, &input.incident_id, VALIDATE)?;
    if input.school_id != row.school_id {
        return Err(Error::Forbidden);
    }
    sanction(
        repo,
        actor,
        &row,
        Sanction {
            id: input.id,
            student_id: input.student_id,
            disciplinary_action_id: input.disciplinary_action_id,
            starts_at: input.starts_at,
            ends_at: input.ends_at,
            notes: input.notes,
            created_at: input.created_at,
        },
        now,
    )
}
pub fn status(
    repo: &impl Incidents,
    actor: &Actor,
    input: SetStatus,
    now: Instant,
) -> Result<Applied> {
    let old = repo
        .applied_action(&input.student_disciplinary_action_id)?
        .ok_or(Error::Forbidden)?;
    let row = load(repo, actor, &old.incident_id, VALIDATE)?;
    let mut applied = old.clone();
    applied.transition(input.status, now)?;
    repo.store_applied(&applied)?;
    decision(
        repo,
        actor,
        &row,
        Some(Decision::Action(Box::new(old))),
        Decision::Action(Box::new(applied.clone())),
        now,
    )?;
    Ok(applied)
}
fn resolving(repo: &impl Incidents, actor: &Actor, id: &str) -> Result<Incident> {
    let row = load(repo, actor, id, VALIDATE)?;
    row.open()?;
    for link in repo.participants_of(std::slice::from_ref(&row.id))? {
        if !actor.school_grant(VALIDATE) {
            student(repo, actor, &row, &link.student_id, VALIDATE)?
        }
    }
    Ok(row)
}
fn finish(
    repo: &impl Incidents,
    actor: &Actor,
    previous: Incident,
    notes: Option<String>,
    now: Instant,
) -> Result<Incident> {
    let mut row = previous.clone();
    row.resolve(notes, actor.profile(), now)?;
    repo.store_incident(&row)?;
    decision(
        repo,
        actor,
        &row,
        Some(Decision::Incident(Box::new(previous))),
        Decision::Incident(Box::new(row.clone())),
        now,
    )?;
    Ok(row)
}
pub fn resolve(
    repo: &impl Incidents,
    actor: &Actor,
    cmd: Resolve,
    now: Instant,
) -> Result<Incident> {
    let row = resolving(repo, actor, &cmd.incident_id)?;
    finish(repo, actor, row, cmd.resolution_notes, now)
}
pub fn outcomes(
    repo: &impl Incidents,
    actor: &Actor,
    cmd: Decisions,
    now: Instant,
) -> Result<Outcomes> {
    let row = resolving(repo, actor, &cmd.incident_id)?;
    cmd.validate()?;
    let mut involvements = vec![];
    let mut sanctions = vec![];
    for input in cmd.involved_students {
        student(repo, actor, &row, &input.student_id, VALIDATE)?;
        involvements.push(persist_link(repo, actor, &row, input, true, now)?)
    }
    for input in cmd.sanctions {
        sanctions.push(sanction(repo, actor, &row, input, now)?)
    }
    let incident = finish(repo, actor, row, cmd.resolution_notes, now)?;
    Ok(Outcomes {
        incident,
        involvements,
        sanctions,
    })
}
