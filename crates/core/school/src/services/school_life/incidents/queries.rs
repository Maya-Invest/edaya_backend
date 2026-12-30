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

/// Entity access follows the class and school Grants, independent of authorship.
pub struct VisibleIncidents<'a, R> {
    repo: &'a R,
    classes: Vec<ClassId>,
    include_unassigned: bool,
}

impl<R: Incidents> VisibleIncidents<'_, R> {
    pub fn get(&self, id: &str) -> Result<Incident> {
        self.repo
            .incident_rows(&self.classes, self.include_unassigned, Some(id))?
            .pop()
            .ok_or(Error::Missing)
    }

    pub fn all(&self) -> Result<Vec<Incident>> {
        self.repo
            .incident_rows(&self.classes, self.include_unassigned, None)
    }
}

pub fn visible<'a, R: Incidents>(repo: &'a R, actor: &Actor) -> Result<VisibleIncidents<'a, R>> {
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
    Ok(VisibleIncidents {
        repo,
        classes: ids,
        include_unassigned: global,
    })
}
pub fn links(repo: &impl Incidents, actor: &Actor) -> Result<Vec<Involvement>> {
    let ids = visible(repo, actor)?
        .all()?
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
    let ids = visible(repo, actor)?
        .all()?
        .into_iter()
        .filter(|r| only.is_none_or(|id| r.id == id))
        .map(|r| r.id)
        .collect::<Vec<_>>();
    repo.sanctions(&ids)
}

pub fn sanctions(
    repo: &impl Incidents,
    actor: &Actor,
    id: &str,
) -> Result<(Vec<Applied>, Vec<DisciplinaryAction>)> {
    let applied = actions(repo, actor, Some(id))?;
    let names = if applied.is_empty() {
        vec![]
    } else {
        catalog(repo, actor)?
            .into_iter()
            .filter(|a| applied.iter().any(|s| s.disciplinary_action_id == a.id))
            .collect()
    };
    Ok((applied, names))
}

pub fn review(
    repo: &impl crate::ports::corrections::Corrections,
    actor: &Actor,
    class: &ClassId,
    id: &str,
) -> Result<(Incident, crate::services::corrections::Eligibility)> {
    let row = detail(repo, actor, class, id)?;
    let proposal = Proposal {
        workflow: "discipline".into(),
        target_id: row.id.clone(),
        title: row.title.clone(),
        description: Some(row.description.clone()),
        kind: row.kind,
        student_ids: vec![],
    };
    let eligibility = crate::services::corrections::eligibility(
        repo,
        actor,
        crate::domain::corrections::Proposal::Incident(proposal),
        None,
    )?;
    Ok((row, eligibility))
}

pub struct LessonOptions {
    pub items: Vec<calendar::LessonSession>,
    pub selected: Option<calendar::LessonSession>,
    pub next: Option<LessonId>,
}
pub fn lesson_options(
    repo: &impl Incidents,
    session: &Session,
    class: &ClassId,
    query: &str,
    selected_id: Option<&LessonId>,
    after: Option<&str>,
) -> Result<LessonOptions> {
    let search = query.trim().to_lowercase();
    let mut selected = None;
    let mut items = Vec::new();
    for row in lessons(repo, session, class)? {
        if selected_id == Some(&row.id) {
            selected = Some(row.clone());
        }
        if items.len() <= 30
            && after.is_none_or(|id| row.id.as_str() > id)
            && format!(
                "{} · {}",
                row.display_label,
                row.starts_at
                    .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
            )
            .to_lowercase()
            .contains(&search)
        {
            items.push(row);
        }
    }
    let next = if items.len() > 30 {
        items.truncate(30);
        items.last().map(|row| row.id.clone())
    } else {
        None
    };
    Ok(LessonOptions {
        items,
        selected,
        next,
    })
}
