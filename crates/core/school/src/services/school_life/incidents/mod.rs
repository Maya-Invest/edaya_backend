use crate::domain::access::authorization::Actor;
use crate::domain::{
    school_life::incidents::{Decision, *},
    *,
};
use crate::ports::school_life::{IncidentCommand as Command, Incidents};
use crate::services::Session;

mod queries;
mod sanctions;

pub use queries::{
    LessonOptions, VisibleIncidents, actions, catalog, detail, lesson_options, lessons, links,
    page, review, sanctions, visible,
};
pub use sanctions::{assign, configure, delete_action, outcomes, resolve, status};

const CREATE: &str = "DISCIPLINE_CREATE";
const MANAGE: &str = "DISCIPLINE_MANAGE";
const VALIDATE: &str = "DISCIPLINE_VALIDATE";
const READ: &str = "DISCIPLINE_READ";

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

/// Bind resumption to the rights affecting the selected list.
pub fn cursor_grants(
    actor: &Actor,
    lesson: bool,
) -> Vec<&crate::domain::access::membership::Grant> {
    actor
        .profile()
        .grants
        .iter()
        .filter(|g| {
            if lesson {
                matches!(
                    g.permission.as_str(),
                    "TIMETABLE_READ" | "ATTENDANCE_RECORD" | "CLASS_LOGBOOK_MANAGE" | CREATE
                )
            } else {
                matches!(g.permission.as_str(), CREATE | READ)
            }
        })
        .collect()
}
