use super::{platform::Administration, staff::StaffWrites};
use edaya_domain::{
    catalog::StaffMember,
    claims::{Acceptance, Decision, Review, Transfer},
    invitation::{Invitation, Purpose, State},
    *,
};

pub trait Claims {
    fn by_digest(&self, digest: &str) -> Result<Option<Invitation>>;
    fn accepted(&self, command: &Acceptance) -> Result<bool>;
    fn outstanding(&self, school: Option<&SchoolId>) -> Result<Option<Transfer>>;
    fn reserve(&self, transfer: &Transfer) -> Result<()>;
    fn cancel(&self, transfer: &Transfer) -> Result<()>;
    fn record(&self, command: &Acceptance, row: &Invitation, now: Instant) -> Result<()>;
}
fn unavailable() -> Error {
    Error::Conflict("INVITATION_UNAVAILABLE", "Invitation is unavailable".into())
}
fn by_id(repo: &impl Administration, id: &str) -> Result<Invitation> {
    if let Some(r) = repo.invitation(id, Purpose::CreationInvitation)? {
        return Ok(r);
    }
    repo.invitation(id, Purpose::OwnershipTransfer)?
        .ok_or_else(unavailable)
}
fn active(repo: &impl Administration, id: &SchoolId) -> Result<platform::Tenant> {
    let t = repo.tenant(id)?.ok_or_else(unavailable)?;
    if !t.policy.active {
        return Err(Error::Conflict(
            "SCHOOL_SUSPENDED",
            "School access is suspended. Account and owner support access remain available.".into(),
        ));
    }
    Ok(t)
}
pub fn review(
    repo: &impl Administration,
    key: &str,
    digest: bool,
    now: Instant,
) -> Result<Option<Review>> {
    let row = if digest {
        let Some(r) = repo.by_digest(key)? else {
            return Ok(None);
        };
        r
    } else {
        by_id(repo, key)?
    };
    if row.status == State::Revoked || row.expires_at <= now {
        if digest {
            return Ok(None);
        }
        return Err(unavailable());
    }
    let name = match &row.school_id {
        Some(id) => active(repo, id)?.name,
        None => "EDaya".into(),
    };
    let masked_contact = format!(
        "{}•••@{}",
        row.email.chars().next().ok_or(Error::Storage)?,
        row.email.split_once('@').ok_or(Error::Storage)?.1
    );
    Ok(Some(Review {
        id: row.id,
        school_id: row.school_id,
        school_name: name,
        version: row.delivery_version,
        kind: if row.outgoing_owner.is_some() {
            "school-ownership"
        } else {
            "school-creation"
        },
        channel: "email",
        value: row.email,
        masked_contact,
        expires_at: row.expires_at.timestamp_millis(),
        accepted_subject_id: row.admitted_subject_id,
        privileged: true,
    }))
}

pub fn accept(
    repo: &impl Administration,
    command: Acceptance,
    now: Instant,
) -> Result<Option<Transfer>> {
    let mut row = by_id(repo, &command.id)?;
    let subject = &command.subject_id;
    if row.status == State::Revoked
        || row.expires_at <= now
        || row.delivery_version != command.version
        || row
            .admitted_subject_id
            .as_ref()
            .is_some_and(|s| s != subject)
    {
        return Err(unavailable());
    }
    let tenant = row
        .school_id
        .as_ref()
        .map(|s| active(repo, s))
        .transpose()?;
    if repo.accepted(&command)? {
        return Ok(None);
    }
    if row.status == State::Consumed {
        if row.consumed_by.as_ref() != Some(subject)
            || tenant.and_then(|t| t.owner_subject_id).as_ref() != Some(subject)
        {
            return Err(unavailable());
        }
        return Ok(None);
    }
    if let Some(tenant) = tenant {
        let outgoing = row.outgoing_owner.ok_or_else(unavailable)?;
        if tenant.owner_subject_id.as_ref() != Some(&outgoing) || &outgoing == subject {
            return Err(unavailable());
        }
        if let Some(in_progress) = repo.outstanding(Some(&tenant.id))? {
            if in_progress.command == command {
                return Ok(Some(in_progress));
            }
            return Err(unavailable());
        }
        let plan = Transfer {
            command,
            school: tenant.id,
            outgoing,
            email: row.email,
            retain: row.retain_outgoing_staff,
            started: now,
        };
        repo.reserve(&plan)?;
        return Ok(Some(plan));
    }
    row.admitted_subject_id = Some(subject.clone());
    row.revision += 1;
    repo.record(&command, &row, now)?;
    Ok(None)
}
pub fn finalize(
    repo: &impl Administration,
    plan: &Transfer,
    result: Decision,
    now: Instant,
) -> Result<Decision> {
    if repo.outstanding(Some(&plan.school))?.as_ref() != Some(plan) {
        return if repo.accepted(&plan.command)? {
            Ok(Decision::Accepted)
        } else {
            Ok(Decision::Unavailable)
        };
    }
    if result == Decision::Accepted {
        let mut row = by_id(repo, &plan.command.id)?;
        if row.status != State::Pending
            || row.delivery_version != plan.command.version
            || row.school_id.as_ref() != Some(&plan.school)
        {
            return Err(Error::Storage);
        }
        row.admitted_subject_id = Some(plan.command.subject_id.clone());
        row.consumed_by = row.admitted_subject_id.clone();
        row.status = State::Consumed;
        row.revision += 1;
        repo.record(&plan.command, &row, now)?;
    }
    repo.cancel(plan)?;
    Ok(result)
}
pub trait Ownership: StaffWrites {
    fn ownership_receipt(&self, plan: &Transfer) -> Result<Option<Decision>>;
    fn store_receipt(&self, plan: &Transfer, result: Decision) -> Result<()>;
    fn save_owner(&self, school: &School, member: &StaffMember) -> Result<()>;
    fn actor_id(&self) -> Result<ActorId>;
}

pub fn apply(repo: &impl Ownership, plan: &Transfer) -> Result<Decision> {
    if let Some(d) = repo.ownership_receipt(plan)? {
        return Ok(d);
    }
    let result = change_owner(repo, plan)?;
    repo.store_receipt(plan, result)?;
    Ok(result)
}
fn change_owner(repo: &impl Ownership, plan: &Transfer) -> Result<Decision> {
    let mut school = repo.school_info()?;
    let subject = &plan.command.subject_id;
    if school.id != plan.school
        || school.owner_subject_id.as_ref() != Some(&plan.outgoing)
        || subject == &plan.outgoing
    {
        return Ok(Decision::Unavailable);
    }
    let members = repo.members()?;
    let mut incoming = None;
    for member in &members {
        if member.school_id != school.id {
            return Err(Error::Storage);
        }
        if member.subject_id.as_ref() == Some(subject) {
            if !member.is_active || member.account_kind != "human" {
                return Ok(Decision::Inactive);
            }
            if incoming.is_none() {
                incoming = Some(member.clone())
            }
        }
    }
    let member = match incoming {
        Some(m) => m,
        None => StaffMember {
            id: repo.actor_id()?,
            school_id: school.id.clone(),
            first_name: "Owner".into(),
            last_name: "Account".into(),
            email: Some(plan.email.clone()),
            subject_id: Some(subject.clone()),
            account_kind: "human".into(),
            is_active: true,
            created_at: plan.started,
            identifier: None,
            photo_url: None,
            phone: None,
            notification_email: None,
            notification_phone: None,
            name: None,
            short_name: None,
            service_id: None,
            created_by_subject_id: None,
            service_elevated: false,
            onboarding_wizard_completed_at: None,
            onboarding_max_reached_step: None,
            profile_role: None,
        },
    };
    if !plan.retain {
        for mut old in members
            .into_iter()
            .filter(|m| m.subject_id.as_ref() == Some(&plan.outgoing))
        {
            old.is_active = false;
            repo.store_member(&old)?;
        }
    }
    school.owner_subject_id = Some(subject.clone());
    school.pending_owner_staff_id = None;
    repo.store_member(&member)?;
    repo.save_owner(&school, &member)?;
    Ok(Decision::Accepted)
}
