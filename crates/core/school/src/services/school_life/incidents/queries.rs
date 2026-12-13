use super::*;
use crate::domain::timetable::calendar;

pub fn page(
    repo: &impl Incidents,
    actor: &Actor,
    id: &ClassId,
    before: Option<(Instant, String)>,
) -> Result<Vec<(Incident, bool)>> {
    let class = repo.class(id)?;
    if actor.profile().kind != Kind::Teacher
        || !allowed(actor, READ, &class)
        || !allowed(actor, CREATE, &class)
    {
        return Err(Error::Forbidden);
    }
    repo.authored(&actor.profile().actor_id, id, before)
}
pub fn detail(repo: &impl Incidents, actor: &Actor, class: &ClassId, id: &str) -> Result<Incident> {
    let row = load(repo, actor, id, READ)?;
    if actor.profile().kind != Kind::Teacher
        || row.reporter_id != actor.profile().actor_id
        || row.class_group_id.as_ref() != Some(class)
    {
        return Err(Error::Forbidden);
    }
    Ok(row)
}
pub fn lessons(
    repo: &impl Incidents,
    session: &Session,
    class: &ClassId,
) -> Result<Vec<calendar::LessonSession>> {
    session
        .actor
        .require_staff(&session.actor.profile().school_id)?;
    let mut rows = crate::services::timetable::calendar::lessons(repo, session)?;
    rows.retain(|l| &l.class_group_id == class);
    rows.sort_by(|a, b| a.id.as_str().cmp(b.id.as_str()));
    Ok(rows)
}
pub fn incidents(repo: &impl Incidents, actor: &Actor) -> Result<Vec<Incident>> {
    if !matches!(actor.profile().kind, Kind::Staff | Kind::Teacher) {
        return Err(Error::Forbidden);
    }
    let ids = repo
        .classes()?
        .into_iter()
        .filter(|c| allowed(actor, READ, c))
        .map(|c| c.id)
        .collect::<Vec<_>>();
    let global = actor.school_grant(READ);
    if !global && ids.is_empty() {
        return Err(Error::Forbidden);
    }
    repo.incident_rows(&ids, global)
}
pub fn links(repo: &impl Incidents, actor: &Actor) -> Result<Vec<Involvement>> {
    let ids = incidents(repo, actor)?
        .into_iter()
        .map(|r| r.id)
        .collect::<Vec<_>>();
    repo.participants_of(&ids)
}
pub fn catalog(repo: &impl Incidents, actor: &Actor) -> Result<Vec<DisciplinaryAction>> {
    actor.require_staff(&actor.profile().school_id)?;
    if !actor.school_grant(READ) {
        return Err(Error::Forbidden);
    }
    repo.action_catalog()
}
pub fn actions(repo: &impl Incidents, actor: &Actor, only: Option<&str>) -> Result<Vec<Applied>> {
    actor.require_staff(&actor.profile().school_id)?;
    let ids = incidents(repo, actor)?
        .into_iter()
        .filter(|r| only.is_none_or(|id| r.id == id))
        .map(|r| r.id)
        .collect::<Vec<_>>();
    repo.sanctions(&ids)
}
