use super::*;

pub(super) fn by_id(repo: &impl Local, actor: &Actor, id: &str) -> Result<Invite> {
    authorize(actor, "ACCESS_CONTROL_MANAGE")?;
    repo.invite(id)?
        .filter(|r| r.school_id == actor.profile().school_id)
        .ok_or(Error::Forbidden)
}
pub fn revoke(repo: &impl Local, actor: &Actor, cmd: Revoke) -> Result<Invite> {
    let mut row = by_id(repo, actor, &cmd.invitation_id)?;
    if row.status != Status::Revoked {
        row.mark_revoked()?;
        repo.update_invite(&row)?
    }
    Ok(row.public())
}

pub(super) fn recipient(repo: &impl Registry, row: &Invite) -> Result<Person> {
    target(repo, row.kind, &row.target_id, &row.school_id).map_err(|e| match e {
        Error::Forbidden => Error::Conflict(
            "INVITATION_TARGET_NOT_FOUND",
            "Invitation target not found in school".into(),
        ),
        other => other,
    })
}
pub fn review(
    repo: &impl Registry,
    id: &str,
    digest: bool,
    now: Instant,
) -> Result<Option<Review>> {
    let Some(row) = repo.invite(id)? else {
        return Ok(None);
    };
    if digest && (row.status != Status::Pending || row.expires_at <= now) {
        return Ok(None);
    }
    row.usable(now)?;
    let school = repo.school_info()?;
    if school.id != row.school_id {
        return Err(Error::Forbidden);
    }
    if !digest && row.status == Status::Pending && recipient(repo, &row)?.subject().is_some() {
        return Err(Error::Conflict(
            "INVITATION_TARGET_UNAVAILABLE",
            "The invited profile is unavailable".into(),
        ));
    }
    let privileged = row.kind == Kind::Staff
        && (school.pending_owner_staff_id.as_ref() == Some(&row.target_id)
            || repo.elevated(&row.target_id, now)?);
    let kind = match row.kind {
        Kind::Guardian => "guardian",
        Kind::Staff => "staff",
        Kind::Teacher => "teacher",
        _ => return Ok(None),
    };
    Ok(Some(Review {
        id: row.id,
        school_id: Some(school.id),
        school_name: school.name,
        version: 1,
        kind,
        channel: if row.contact_channel == Medium::Email {
            "email"
        } else {
            "phone"
        },
        masked_contact: mask(&row.contact_value),
        value: row.contact_value,
        expires_at: row.expires_at.timestamp_millis(),
        accepted_subject_id: row.accepted_subject_id,
        privileged,
    }))
}

pub fn accept(
    repo: &(impl StaffWrites + TeachingWrites),
    cmd: Acceptance,
    now: Instant,
) -> Result<Person> {
    if cmd.version != 1 {
        return Err(Error::Missing);
    }
    let row = repo.invite(&cmd.id)?.ok_or(Error::Missing)?;
    bind(repo, row, cmd.subject_id, now)
}

pub fn link_subject(
    repo: &(impl StaffWrites + TeachingWrites),
    actor: &Actor,
    cmd: LinkSubject,
) -> Result<Person> {
    let school = repo.school_info()?;
    actor.require_staff(&school.id)?;
    authorize(actor, "ACCESS_CONTROL_MANAGE")?;
    let mut targets = [
        (Kind::Staff, cmd.staff_member_id),
        (Kind::Teacher, cmd.teacher_id),
        (Kind::Guardian, cmd.guardian_id),
        (Kind::Student, cmd.student_id),
    ]
    .into_iter()
    .filter_map(|(kind, id)| id.map(|id| (kind, id)));
    let (Some((kind, id)), None) = (targets.next(), targets.next()) else {
        return Err(Error::Conflict(
            "LINK_ACTOR_SUBJECT_AMBIGUOUS",
            "Exactly one profile is required".into(),
        ));
    };
    // Ownership can only be claimed with the corresponding invitation.
    if kind == Kind::Staff && school.pending_owner_staff_id.as_ref() == Some(&id) {
        return Err(Error::Forbidden);
    }
    let person = if kind == Kind::Student {
        Person::Student(
            repo.registered_student(&StudentId::new(id.as_str())?)?
                .filter(|s| s.school_id == school.id)
                .ok_or(Error::Forbidden)?,
        )
    } else {
        target(repo, kind, &id, &school.id)?
    };
    let profile = Profile {
        subject_id: cmd.subject_id,
        school_id: school.id,
        kind,
        actor_id: id,
        grants: vec![],
    };
    let person = attach(repo, person, &profile, false)?;
    repo.queue_membership(&profile.subject_id)?;
    Ok(person)
}

fn bind(
    repo: &(impl StaffWrites + TeachingWrites),
    mut row: Invite,
    subject: SubjectId,
    now: Instant,
) -> Result<Person> {
    row.usable(now)?;
    let person = recipient(repo, &row)?;
    if row.status == Status::Accepted {
        if row.accepted_subject_id.as_ref() == Some(&subject) && person.subject() == Some(&subject)
        {
            return Ok(person);
        }
        return Err(Error::Conflict(
            "INVITATION_ALREADY_ACCEPTED",
            "This invitation was already used by another account".into(),
        ));
    }
    let owner = row.kind == Kind::Staff
        && repo.school_info()?.pending_owner_staff_id.as_ref() == Some(&row.target_id);
    let profile = Profile {
        subject_id: subject.clone(),
        actor_id: row.target_id.clone(),
        kind: row.kind,
        school_id: row.school_id.clone(),
        grants: vec![],
    };
    let person = attach(repo, person, &profile, owner)?;
    row.status = Status::Accepted;
    row.accepted_at = Some(now);
    row.accepted_subject_id = Some(subject);
    repo.update_invite(&row)?;
    Ok(person)
}

fn attach(
    repo: &(impl StaffWrites + TeachingWrites),
    mut person: Person,
    profile: &Profile,
    owner: bool,
) -> Result<Person> {
    if person.subject().is_some_and(|s| s != &profile.subject_id) {
        return Err(Error::Conflict(
            "ACTOR_SUBJECT_ALREADY_LINKED",
            "The profile is already linked to a different account".into(),
        ));
    }
    if repo.subject_bound(profile.kind, &profile.subject_id, &profile.actor_id)? {
        return Err(Error::Conflict(
            "SUBJECT_ID_ALREADY_LINKED",
            "This subject already has a profile of this kind".into(),
        ));
    }
    person.bind(profile.subject_id.clone());
    match &person {
        Person::Staff(m) => repo.store_member(m)?,
        Person::Teacher(t) => repo.update_teacher(t)?,
        Person::Guardian(g) => repo.save_guardian(g)?,
        Person::Student(s) => repo.update_student(s)?,
    }
    repo.link_profile(profile, owner)?;
    Ok(person)
}
pub fn list(repo: &impl Registry, q: &Inbox, now: Instant) -> Result<Vec<SessionInvite>> {
    let school = repo.school_info()?;
    let mut output = vec![];
    for r in repo.pending_guardians(now)? {
        if !r.matches(&q.addresses) || r.school_id != school.id || r.kind != Kind::Guardian {
            continue;
        }
        let invitee_name = repo
            .registered_guardian(&r.target_id)?
            .map(|g| format!("{} {}", g.first_name, g.last_name))
            .unwrap_or_else(|| "Guardian".into());
        output.push(SessionInvite {
            id: r.id,
            school_name: school.name.clone(),
            expires_at: r.expires_at,
            kind: r.kind,
            status: r.status,
            contact_channel: r.contact_channel,
            invitee_name,
        })
    }
    Ok(output)
}
pub fn accept_guardian(
    repo: &(impl StaffWrites + TeachingWrites),
    subject: &SubjectId,
    q: Inbox,
    now: Instant,
) -> Result<Person> {
    let id = q.id.ok_or(Error::Missing)?;
    let row = repo
        .invite(&id)?
        .filter(|r| r.kind == Kind::Guardian && r.matches(&q.addresses))
        .ok_or(Error::Missing)?;
    if q.selected.as_ref() == Some(&row.school_id)
        && q.kind.is_some()
        && (q.kind != Some(Kind::Guardian) || q.actor.as_ref() != Some(&row.target_id))
    {
        return Err(Error::Conflict(
            "SUBJECT_ALREADY_LINKED",
            "This account is already linked to a school actor".into(),
        ));
    }
    bind(repo, row, subject.clone(), now)
}
