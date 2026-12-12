use crate::{family::Families, placement::Placements};
use edaya_authorization::Actor;
use edaya_domain::{family::Guardian, people::*, *};

#[derive(Clone, Copy)]
pub enum Creation<'a> {
    Staff(&'a staff::Register),
    Teacher(&'a teaching::RegisterTeacher),
    Student(&'a RegisterStudent),
    Guardian(&'a RegisterGuardian),
}
impl Creation<'_> {
    pub fn group(&self) -> &'static str {
        match self {
            Self::Staff(_) => "staff",
            Self::Teacher(_) => "teachers",
            Self::Student(_) => "students",
            Self::Guardian(_) => "guardians",
        }
    }
    pub fn request_id(&self) -> &str {
        match self {
            Self::Staff(c) => &c.request_id,
            Self::Teacher(c) => &c.request_id,
            Self::Student(c) => &c.request_id,
            Self::Guardian(c) => &c.request_id,
        }
    }
    fn authorize(&self, actor: &Actor) -> Result<()> {
        let (school, permission) = match self {
            Self::Staff(c) => (&c.school_id, "STAFF_MANAGE"),
            Self::Teacher(c) => (&c.school_id, "ACCESS_CONTROL_MANAGE"),
            Self::Student(c) => (&c.school_id, "STUDENT_CREATE"),
            Self::Guardian(c) => (&c.school_id, "PARENT_MANAGE"),
        };
        actor.require_staff(school)?;
        if !actor.school_grant(permission) {
            return Err(Error::Forbidden);
        }
        if self.request_id().trim().is_empty() || self.request_id().encode_utf16().count() > 200 {
            return Err(Error::Invalid("Invalid request ID"));
        }
        Ok(())
    }
}

pub trait Registry: Families + Placements + crate::link::Local {
    fn replay_creation(&self, profile: &Profile, creation: Creation<'_>) -> Result<Option<String>>;
    fn finish_creation(
        &self,
        profile: &Profile,
        creation: Creation<'_>,
        id: &str,
        now: Instant,
    ) -> Result<()>;
    fn generate_id(&self) -> String;
    fn registered_student(&self, id: &StudentId) -> Result<Option<Student>>;
    fn registered_guardian(&self, id: &ActorId) -> Result<Option<Guardian>>;
    fn identifier_taken(&self, creation: Creation<'_>, identifier: &str) -> Result<bool>;
    fn insert_student(&self, row: &Student) -> Result<()>;
    fn update_student(&self, row: &Student) -> Result<()>;
    fn insert_guardian(&self, row: &Guardian) -> Result<()>;
    fn delete_guardian(&self, id: &ActorId) -> Result<()>;
    fn guardian_has_dependencies(&self, id: &ActorId) -> Result<bool>;
}
fn replay_conflict() -> Error {
    Error::Conflict(
        "COMMAND_REPLAY_CONFLICT",
        "The created profile is no longer available".into(),
    )
}
fn check_identifier(
    repo: &impl Registry,
    creation: Creation<'_>,
    identifier: Option<&str>,
) -> Result<()> {
    if let Some(value) = identifier
        && repo.identifier_taken(creation, value)?
    {
        return Err(Error::Conflict(
            "IDENTIFIER_UNAVAILABLE",
            "This identifier is unavailable".into(),
        ));
    }
    Ok(())
}
pub fn register_student(
    repo: &impl Registry,
    actor: &Actor,
    cmd: RegisterStudent,
    now: Instant,
) -> Result<Student> {
    let creation = Creation::Student(&cmd);
    creation.authorize(actor)?;
    let profile = actor.profile();
    if let Some(id) = repo.replay_creation(profile, creation)? {
        let row = repo
            .registered_student(&StudentId::new(&id)?)?
            .ok_or_else(replay_conflict)?;
        if row.school_id != profile.school_id {
            return Err(Error::Forbidden);
        }
        return Ok(row);
    }
    let id = match &cmd.id {
        Some(id) => id.clone(),
        None => StudentId::new(&repo.generate_id())?,
    };
    if repo.registered_student(&id)?.is_some() {
        return Err(Error::Conflict(
            "STUDENT_ID_ALREADY_EXISTS",
            format!("Student id {id} already exists"),
        ));
    }
    let row = cmd.clone().make(id, now)?;
    check_identifier(repo, creation, row.identifier.as_deref())?;
    repo.insert_student(&row)?;
    repo.finish_creation(profile, creation, row.id.as_str(), now)?;
    Ok(row)
}
pub fn register_guardian(
    repo: &impl Registry,
    actor: &Actor,
    cmd: RegisterGuardian,
    issuer: &crate::link::Issuer<'_>,
    now: Instant,
) -> Result<Guardian> {
    let creation = Creation::Guardian(&cmd);
    creation.authorize(actor)?;
    let profile = actor.profile();
    if let Some(id) = repo.replay_creation(profile, creation)? {
        let row = repo
            .registered_guardian(&ActorId::new(&id)?)?
            .ok_or_else(replay_conflict)?;
        if row.school_id != profile.school_id {
            return Err(Error::Forbidden);
        }
        return Ok(row);
    }
    let id = match &cmd.id {
        Some(id) => id.clone(),
        None => ActorId::new(&repo.generate_id())?,
    };
    if repo.registered_guardian(&id)?.is_some() {
        return Err(Error::Conflict(
            "GUARDIAN_ID_ALREADY_EXISTS",
            format!("Guardian id {id} already exists"),
        ));
    }
    let row = cmd.clone().make(id, now)?;
    check_identifier(repo, creation, row.identifier.as_deref())?;
    repo.insert_guardian(&row)?;
    issuer.schedule(
        repo,
        actor,
        Kind::Guardian,
        &row.id,
        row.email.as_deref(),
        cmd.send_account_invitation,
    )?;
    repo.finish_creation(profile, creation, row.id.as_str(), now)?;
    Ok(row)
}
pub fn remove_guardian(repo: &impl Registry, actor: &Actor, id: &ActorId) -> Result<()> {
    actor.manage_guardian()?;
    if repo.guardian(id)?.school_id != actor.profile().school_id {
        return Err(Error::Forbidden);
    }
    if repo.guardian_has_dependencies(id)? {
        return Err(Error::Conflict(
            "GUARDIAN_HAS_DEPENDENCIES",
            format!("Cannot delete guardian {id}: dependent records still exist"),
        ));
    }
    repo.delete_guardian(id)
}
pub enum Edit {
    Profile(Box<UpdateStudent>),
    Status(StudentId, String),
}
pub fn edit_student(repo: &impl Registry, actor: &Actor, edit: Edit) -> Result<Student> {
    let id = match &edit {
        Edit::Profile(cmd) => &cmd.student_id,
        Edit::Status(id, _) => id,
    };
    if actor.profile().kind != Kind::Staff || !actor.school_grant("STUDENT_MANAGE") {
        return Err(Error::Forbidden);
    }
    let current = repo.student(id)?;
    actor.require_staff(&current.school_id)?;
    let next = match edit {
        Edit::Profile(p) => current.update(*p)?,
        Edit::Status(_, status) => current.set_status(status)?,
    };
    repo.update_student(&next)?;
    Ok(next)
}
pub fn register_teacher(
    repo: &impl crate::teaching::TeachingWrites,
    actor: &Actor,
    cmd: teaching::RegisterTeacher,
    issuer: &crate::link::Issuer<'_>,
    now: Instant,
) -> Result<teaching::Teacher> {
    let creation = Creation::Teacher(&cmd);
    creation.authorize(actor)?;
    let profile = actor.profile();
    if let Some(id) = repo.replay_creation(profile, creation)? {
        let row = repo
            .teachers(Some(&ActorId::new(&id)?))?
            .pop()
            .ok_or_else(replay_conflict)?;
        actor.require_staff(&row.school_id)?;
        return Ok(row);
    }
    let id = match &cmd.id {
        Some(id) => id.clone(),
        None => ActorId::new(&repo.generate_id())?,
    };
    if !repo.teachers(Some(&id))?.is_empty() {
        return Err(Error::Conflict(
            "TEACHER_ID_ALREADY_EXISTS",
            format!("Teacher id {id} already exists"),
        ));
    }
    let row = cmd.clone().create(id, now)?;
    check_identifier(repo, creation, row.identifier.as_deref())?;
    repo.insert_teacher(&row)?;
    issuer.schedule(
        repo,
        actor,
        Kind::Teacher,
        &row.id,
        row.email.as_deref(),
        cmd.send_account_invitation,
    )?;
    repo.finish_creation(profile, creation, row.id.as_str(), now)?;
    Ok(row)
}
pub fn register_staff(
    repo: &impl crate::staff::StaffWrites,
    actor: &Actor,
    cmd: staff::Register,
    issuer: &crate::link::Issuer<'_>,
    now: Instant,
) -> Result<catalog::StaffMember> {
    let creation = Creation::Staff(&cmd);
    creation.authorize(actor)?;
    let profile = actor.profile();
    if let Some(id) = repo.replay_creation(profile, creation)? {
        let row = repo
            .staff(&ActorId::new(&id)?)?
            .ok_or_else(replay_conflict)?;
        actor.require_staff(&row.school_id)?;
        return Ok(row);
    }
    let id = match &cmd.id {
        Some(id) => id.clone(),
        None => ActorId::new(&repo.generate_id())?,
    };
    if repo.staff(&id)?.is_some() {
        return Err(Error::Conflict(
            "STAFF_MEMBER_ID_ALREADY_EXISTS",
            format!("Staff member id {id} already exists"),
        ));
    }
    let row = cmd.clone().create(id, now)?;
    check_identifier(repo, creation, row.identifier.as_deref())?;
    repo.store_member(&row)?;
    issuer.schedule(
        repo,
        actor,
        Kind::Staff,
        &row.id,
        row.email.as_deref(),
        cmd.send_account_invitation,
    )?;
    repo.finish_creation(profile, creation, row.id.as_str(), now)?;
    Ok(row)
}
pub(crate) fn require_student_in_year(
    repo: &impl Registry,
    a: &Actor,
    permission: &str,
    student: &StudentId,
    year: &YearId,
) -> Result<()> {
    a.require_student_in_year(
        permission,
        student,
        year,
        &repo.classes()?,
        &repo.history(student)?,
    )?;
    if !repo.has_year(year)?
        || repo
            .registered_student(student)?
            .is_none_or(|s| s.school_id != a.profile().school_id)
    {
        return Err(Error::Forbidden);
    }
    Ok(())
}
