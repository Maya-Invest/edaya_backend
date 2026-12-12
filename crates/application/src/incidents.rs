use crate::{Session, logbook::Logbook};
use edaya_authorization::Actor;
use edaya_domain::{
    incidents::{Decision, *},
    *,
};
const CREATE: &str = "DISCIPLINE_CREATE";
const MANAGE: &str = "DISCIPLINE_MANAGE";
const VALIDATE: &str = "DISCIPLINE_VALIDATE";
const READ: &str = "DISCIPLINE_READ";

#[derive(Clone, Copy)]
pub enum Command<'a> {
    Edit(&'a Edit),
    Follow(&'a Follow),
    Takeover(&'a Takeover),
}
pub trait Incidents: Logbook {
    fn incident(&self, id: &str) -> Result<Option<Incident>>;
    fn incident_rows(&self, classes: &[ClassId], include_unassigned: bool)
    -> Result<Vec<Incident>>;
    fn store_incident(&self, row: &Incident) -> Result<()>;
    fn delete_incident(&self, id: &str) -> Result<()>;
    fn participants_of(&self, ids: &[String]) -> Result<Vec<Involvement>>;
    fn involvement(&self, id: &str) -> Result<Option<Involvement>>;
    fn store_involvement(&self, row: &Involvement) -> Result<()>;
    fn notify_involvement(&self, actor: &Profile, row: &Involvement, now: Instant) -> Result<()>;
    fn delete_involvement(&self, id: &str) -> Result<()>;
    fn action_catalog(&self) -> Result<Vec<DisciplinaryAction>>;
    fn store_action(&self, row: &DisciplinaryAction) -> Result<()>;
    fn remove_action(&self, id: &str) -> Result<()>;
    fn action_in_use(&self, id: &str) -> Result<bool>;
    fn sanctions(&self, ids: &[String]) -> Result<Vec<Applied>>;
    fn applied_action(&self, id: &str) -> Result<Option<Applied>>;
    fn store_applied(&self, row: &Applied) -> Result<()>;
    fn incident_state(&self, id: &str) -> Result<Option<State>>;
    fn save_incident_state(&self, row: &State) -> Result<()>;
    fn incident_replay(&self, p: &Profile, cmd: Command<'_>) -> Result<Option<State>>;
    fn incident_commit(
        &self,
        p: &Profile,
        cmd: Command<'_>,
        state: &State,
        now: Instant,
    ) -> Result<()>;
    fn authored(
        &self,
        teacher: &ActorId,
        class: &ClassId,
        before: Option<(Instant, String)>,
    ) -> Result<Vec<(Incident, bool)>>;
}

fn allowed(actor: &Actor, permission: &str, class: &Class) -> bool {
    actor.year().is_none_or(|y| y == &class.academic_year_id)
        && actor.class_access(permission, class)
}
fn authorize(
    repo: &impl Incidents,
    actor: &Actor,
    row: &Incident,
    permission: &str,
) -> Result<Option<Class>> {
    if actor.profile().school_id != row.school_id
        || !matches!(actor.profile().kind, Kind::Staff | Kind::Teacher)
        || actor.profile().kind == Kind::Teacher && !matches!(permission, CREATE | READ)
    {
        return Err(Error::Forbidden);
    }
    if let Some(id) = &row.class_group_id {
        let class = repo.class(id)?;
        if !allowed(actor, permission, &class) {
            return Err(Error::Forbidden);
        }
        return Ok(Some(class));
    }
    if !actor.school_grant(permission) {
        return Err(Error::Forbidden);
    }
    Ok(None)
}
fn load(repo: &impl Incidents, actor: &Actor, id: &str, permission: &str) -> Result<Incident> {
    let row = repo.incident(id.trim())?.ok_or(Error::Forbidden)?;
    authorize(repo, actor, &row, permission)?;
    Ok(row)
}
fn check_lesson(
    repo: &impl Incidents,
    actor: &Actor,
    row: &Incident,
    permission: &str,
) -> Result<()> {
    if let Some(id) = &row.lesson_session_id {
        let lesson = repo.lesson(id)?;
        if row
            .class_group_id
            .as_ref()
            .is_some_and(|c| c != &lesson.class_group_id)
            || !allowed(actor, permission, &repo.class(&lesson.class_group_id)?)
        {
            return Err(Error::Forbidden);
        }
    }
    Ok(())
}
fn student(
    repo: &impl Incidents,
    actor: &Actor,
    row: &Incident,
    id: &StudentId,
    permission: &str,
) -> Result<()> {
    if repo.student(id)?.school_id != row.school_id {
        return Err(Error::Forbidden);
    }
    if let Some(c) = &row.class_group_id
        && !repo
            .history(id)?
            .iter()
            .any(|e| e.class_group_id == *c && e.active())
    {
        if !actor.school_grant(permission) {
            return Err(Error::Forbidden);
        }
        return Err(Error::Conflict(
            "ACTIVE_ENROLLMENT_REQUIRED",
            format!("Student {id} does not have an active enrollment in classGroup {c}"),
        ));
    }
    Ok(())
}
pub fn record(
    repo: &impl Incidents,
    actor: &Actor,
    input: Record,
    now: Instant,
) -> Result<Incident> {
    let row = input.create(actor.profile(), now)?;
    authorize(repo, actor, &row, CREATE)?;
    check_lesson(repo, actor, &row, CREATE)?;
    if let Some(existing) = repo.incident(&row.id)? {
        authorize(repo, actor, &existing, CREATE)?;
        if existing.reporter_id == row.reporter_id
            && existing.class_group_id == row.class_group_id
            && existing.lesson_session_id == row.lesson_session_id
            && existing.title == row.title
            && existing.description == row.description
            && existing.date == row.date
            && existing.kind == row.kind
        {
            return Ok(existing);
        }
        return Err(Error::Forbidden);
    }
    repo.store_incident(&row)?;
    Ok(row)
}
pub fn update(
    repo: &impl Incidents,
    actor: &Actor,
    input: Update,
    now: Instant,
) -> Result<Incident> {
    let mut row = load(repo, actor, &input.incident_id, MANAGE)?;
    row.revise(input, now)?;
    check_lesson(repo, actor, &row, MANAGE)?;
    repo.store_incident(&row)?;
    Ok(row)
}
pub fn remove(repo: &impl Incidents, actor: &Actor, id: &str) -> Result<()> {
    let row = load(repo, actor, id, MANAGE)?;
    let ids = std::slice::from_ref(&row.id);
    if !repo.participants_of(ids)?.is_empty() || !repo.sanctions(ids)?.is_empty() {
        return Err(Error::Conflict(
            "INCIDENT_HAS_DEPENDENCIES",
            format!("Cannot delete incident {id}: dependent records still exist"),
        ));
    }
    repo.delete_incident(&row.id)
}
fn persist_link(
    repo: &impl Incidents,
    actor: &Actor,
    row: &Incident,
    input: Participant,
    upsert: bool,
    now: Instant,
) -> Result<Involvement> {
    let existing = repo
        .participants_of(std::slice::from_ref(&row.id))?
        .into_iter()
        .find(|r| r.student_id == input.student_id);
    let link = if let Some(mut previous) = existing {
        if !upsert {
            return Err(Error::Conflict(
                "STUDENT_ALREADY_LINKED_TO_INCIDENT",
                format!(
                    "Student {} is already linked to incident {}",
                    input.student_id, row.id
                ),
            ));
        }
        let before = previous.clone();
        previous.role = input.role;
        if let Some(notes) = input.notes {
            previous.notes = note(notes)?
        }
        if previous == before {
            return Ok(previous);
        }
        authorize(repo, actor, row, MANAGE)?;
        repo.store_involvement(&previous)?;
        return Ok(previous);
    } else {
        let id = required(&input.id)?;
        if repo.involvement(&id)?.is_some() {
            return Err(Error::Forbidden);
        }
        authorize(repo, actor, row, CREATE)?;
        Involvement {
            id,
            incident_id: row.id.clone(),
            student_id: input.student_id,
            role: input.role,
            notes: note(input.notes.flatten())?,
            created_at: input.created_at.unwrap_or(now),
        }
    };
    repo.store_involvement(&link)?;
    repo.notify_involvement(actor.profile(), &link, now)?;
    Ok(link)
}
pub fn add(repo: &impl Incidents, actor: &Actor, cmd: Linked, now: Instant) -> Result<Involvement> {
    let row = load(repo, actor, &cmd.incident_id, CREATE)?;
    student(repo, actor, &row, &cmd.student_id, CREATE)?;
    if actor.profile().kind == Kind::Teacher
        && (row.reporter_id != actor.profile().actor_id
            || row.status != "open"
            || repo.incident_state(&row.id)?.is_some_and(|s| s.locked)
            || !repo.sanctions(std::slice::from_ref(&row.id))?.is_empty())
    {
        return Err(correction_required());
    }
    persist_link(
        repo,
        actor,
        &row,
        Participant {
            id: cmd.id,
            student_id: cmd.student_id,
            role: cmd.role,
            notes: cmd.notes,
            created_at: cmd.created_at,
        },
        false,
        now,
    )
}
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
pub struct Target {
    pub class: Class,
    pub snapshot: Snapshot,
    pub state: State,
}
impl Target {
    pub fn load(
        repo: &impl Incidents,
        actor: &Actor,
        input: &Proposal,
        review: bool,
    ) -> Result<Self> {
        let permission = if review { VALIDATE } else { CREATE };
        let row = load(repo, actor, &input.target_id, permission)?;
        if actor.profile().kind == Kind::Teacher && row.reporter_id != actor.profile().actor_id {
            return Err(Error::Forbidden);
        }
        let class = repo.class(row.class_group_id.as_ref().ok_or(Error::Forbidden)?)?;
        let ids = std::slice::from_ref(&row.id);
        let participants = repo.participants_of(ids)?;
        for id in &input.student_ids {
            if !participants.iter().any(|p| &p.student_id == id) {
                student(repo, actor, &row, id, permission).map_err(|e| {
                    if matches!(e, Error::Storage) {
                        e
                    } else {
                        Error::Forbidden
                    }
                })?
            }
        }
        let actions = repo.sanctions(ids)?;
        let state = repo
            .incident_state(&row.id)?
            .unwrap_or_else(|| State::initial(&row));
        Ok(Self {
            class,
            snapshot: Snapshot {
                incident: row,
                participants,
                actions,
            },
            state,
        })
    }
    pub fn locked(&self) -> bool {
        self.state.locked || self.snapshot.has_outcomes()
    }
    pub fn apply(
        mut self,
        repo: &impl Incidents,
        p: &Profile,
        next: &Proposal,
        now: Instant,
    ) -> Result<State> {
        let mut row = self.snapshot.incident.clone();
        row.title = next.title.clone();
        row.description = required(next.description.as_deref().unwrap_or_default())?;
        row.kind = next.kind;
        row.updated_at = now;
        repo.store_incident(&row)?;
        for link in &self.snapshot.participants {
            if !next.student_ids.contains(&link.student_id) {
                repo.delete_involvement(&link.id)?
            }
        }
        let mut added = std::collections::HashSet::new();
        for id in &next.student_ids {
            if !self
                .snapshot
                .participants
                .iter()
                .any(|item| item.student_id == *id)
                && added.insert(id)
            {
                let link = Involvement {
                    id: repo.generate_id(),
                    incident_id: row.id.clone(),
                    student_id: id.clone(),
                    role: Role::Subject,
                    notes: None,
                    created_at: now,
                };
                repo.store_involvement(&link)?;
            }
        }
        self.state.locked = self.locked();
        let payload = Payload {
            outcomes_need_review: Some(self.snapshot.has_outcomes()),
            before: Some(Box::new(self.snapshot)),
            proposal: Some(next.clone()),
            ..Default::default()
        };
        self.state.append(p, "correction_approved", payload, now)?;
        repo.save_incident_state(&self.state)?;
        Ok(self.state)
    }
}

fn correction_required() -> Error {
    Error::Conflict(
        "CORRECTION_REQUIRED",
        "Staff have taken over this incident; request a correction".into(),
    )
}
pub fn edit(repo: &impl Incidents, actor: &Actor, mut cmd: Edit, now: Instant) -> Result<State> {
    request_id(&mut cmd.request_id)?;
    cmd.proposal.clean()?;
    let target = Target::load(repo, actor, &cmd.proposal, false)?;
    let key = Command::Edit(&cmd);
    let p = actor.profile();
    if let Some(result) = repo.incident_replay(p, key)? {
        return Ok(result);
    }
    if target.locked() {
        return Err(correction_required());
    }
    if target.state.version != cmd.expected_version {
        return Err(Error::Conflict(
            "CORRECTION_SOURCE_CHANGED",
            "The incident changed".into(),
        ));
    }
    let result = target.apply(repo, p, &cmd.proposal, now)?;
    repo.incident_commit(p, key, &result, now)?;
    Ok(result)
}
pub fn follow(
    repo: &impl Incidents,
    actor: &Actor,
    mut cmd: Follow,
    now: Instant,
) -> Result<State> {
    request_id(&mut cmd.request_id)?;
    cmd.incident_id = required(&cmd.incident_id)?;
    cmd.text = required(&cmd.text)?;
    if cmd.text.encode_utf16().count() > 20000 {
        return Err(Error::Invalid("Follow-up is too long"));
    }
    let row = load(repo, actor, &cmd.incident_id, CREATE)?;
    let p = actor.profile();
    let key = Command::Follow(&cmd);
    if let Some(result) = repo.incident_replay(p, key)? {
        return Ok(result);
    }
    let mut state = repo
        .incident_state(&row.id)?
        .unwrap_or_else(|| State::initial(&row));
    state.append(
        p,
        "follow_up",
        Payload {
            text: Some(cmd.text.clone()),
            ..Default::default()
        },
        now,
    )?;
    repo.save_incident_state(&state)?;
    repo.incident_commit(p, key, &state, now)?;
    Ok(state)
}
pub fn take_over(
    repo: &impl Incidents,
    actor: &Actor,
    mut cmd: Takeover,
    now: Instant,
) -> Result<State> {
    request_id(&mut cmd.request_id)?;
    cmd.incident_id = required(&cmd.incident_id)?;
    let row = load(repo, actor, &cmd.incident_id, VALIDATE)?;
    let p = actor.profile();
    let key = Command::Takeover(&cmd);
    if let Some(result) = repo.incident_replay(p, key)? {
        return Ok(result);
    }
    let mut state = repo
        .incident_state(&row.id)?
        .unwrap_or_else(|| State::initial(&row));
    if !state.locked {
        state.append(p, "taken_over", Payload::default(), now)?;
        repo.save_incident_state(&state)?
    }
    repo.incident_commit(p, key, &state, now)?;
    Ok(state)
}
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
    let mut rows = crate::calendar::lessons(repo, session)?;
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
