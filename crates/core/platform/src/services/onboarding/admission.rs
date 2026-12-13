use crate::{
    domain::{
        integrations::{Access, Client},
        onboarding::{
            Admission, Application, Publication, conflict,
            invitation::{Purpose, State},
            replay_conflict,
        },
        *,
    },
    ports::{Credentials, onboarding::Admissions},
};

pub struct Applicant<'a> {
    pub principal: &'a Principal,
    pub email: Option<String>,
    pub selected: Option<SchoolId>,
    pub digest: String,
}

pub fn admit(
    repo: &impl Admissions,
    caller: Applicant<'_>,
    reg: &Application,
    now: Instant,
) -> Result<Admission> {
    let p = caller.principal;
    if p.teacher_scope.is_some() || p.assurance == Assurance::Standard {
        return Err(Error::Forbidden);
    }
    let mut school = reg.id.clone();
    let selected = reg.has_draft && caller.selected.is_some() && caller.selected == school;
    let mut invitation = reg.creation_invitation_id.clone();
    let mut consumed = false;
    if selected
        && repo
            .tenant(school.as_ref().ok_or(Error::Forbidden)?)?
            .is_some()
    {
        invitation = None;
    } else {
        if reg.has_draft && invitation.is_none() {
            return Err(Error::Conflict(
                "PUBLIC_SCHOOL_REGISTRATION_DISABLED",
                "Public school registration is disabled".into(),
            ));
        }
        let required = || {
            Error::Conflict(
                "CREATION_INVITATION_REQUIRED",
                "Accept a school creation invitation before onboarding".into(),
            )
        };
        let row = repo
            .invitation(
                invitation.as_deref().ok_or_else(required)?,
                Purpose::CreationInvitation,
            )?
            .ok_or_else(required)?;
        if row.status == State::Revoked
            || row.admitted_subject_id.as_ref() != Some(&p.subject)
            || !caller
                .email
                .as_ref()
                .is_some_and(|e| row.email.eq_ignore_ascii_case(e.trim()))
        {
            return Err(required());
        }
        if row.status == State::Consumed {
            consumed = true;
            if reg.has_draft && school != row.school_id {
                return Err(conflict("CREATION_INVITATION_CONSUMED"));
            }
            school = Some(
                row.school_id
                    .ok_or_else(|| conflict("CREATION_INVITATION_CONSUMED"))?,
            );
        } else if row.expires_at <= now && repo.reservation(invitation.as_deref(), None)?.is_none()
        {
            return Err(conflict("CREATION_INVITATION_EXPIRED"));
        }
    }
    if let Some(pending) = repo.reservation(invitation.as_deref(), school.as_ref())? {
        if pending.subject != p.subject
            || pending.invitation != invitation
            || pending.digest != caller.digest
        {
            return Err(replay_conflict());
        }
        return Ok(pending);
    }
    let school = school.unwrap_or(SchoolId::new(&repo.invitation_id())?);
    let tenant = repo.tenant(&school)?;
    let existing = tenant.is_some();
    if let Some(tenant) = tenant {
        if !tenant.policy.active {
            return Err(Error::Suspended);
        }
        if !selected && !consumed {
            return Err(conflict("ONBOARDING_ID_ALREADY_USED"));
        }
        if tenant.owner_subject_id.as_ref() != Some(&p.subject) {
            return Err(if consumed {
                conflict("CREATION_INVITATION_CONSUMED")
            } else {
                Error::Forbidden
            });
        }
    } else if consumed || invitation.is_none() {
        return Err(Error::Forbidden);
    }
    let plan = Admission {
        id: repo.invitation_id(),
        school,
        actor: reg
            .owner_staff_id
            .clone()
            .unwrap_or(ActorId::new(&repo.invitation_id())?),
        subject: p.subject.clone(),
        email: caller.email,
        invitation,
        digest: caller.digest,
        existing,
    };
    if !existing {
        repo.reserve_creation(&plan)?
    }
    Ok(plan)
}

pub fn publish(
    repo: &impl Admissions,
    plan: &Admission,
    s: &Publication,
    credentials: &impl Credentials,
) -> Result<()> {
    if s.id != plan.school || s.owner_subject_id.as_ref() != Some(&plan.subject) {
        return Err(Error::Forbidden);
    }
    if let Some(t) = repo.tenant(&s.id)? {
        if !t.policy.active {
            return Err(Error::Suspended);
        }
        if t.owner_subject_id != s.owner_subject_id {
            return Err(replay_conflict());
        }
        if s.completed {
            repo.project_completed(&s.id, &plan.subject)?
        }
        return Ok(());
    }
    let reservation = repo
        .reservation(None, Some(&s.id))?
        .ok_or(Error::Forbidden)?;
    if plan.existing
        || reservation.id != plan.id
        || reservation.subject != plan.subject
        || reservation.digest != plan.digest
        || reservation.invitation != plan.invitation
    {
        return Err(Error::Forbidden);
    }
    let complete = s.completed;
    let tenant = Tenant {
        id: s.id.clone(),
        name: s.name.clone(),
        short_name: s.short_name.clone().unwrap_or_else(|| s.name.clone()),
        country: s.country.clone(),
        city: s.city.clone(),
        owner_subject_id: s.owner_subject_id.clone(),
        created_at: s.created_at,
        revision: 0,
        onboarding_completed: complete,
        onboarding_step: if complete { 4 } else { 1 },
        policy: SchoolPolicy {
            active: true,
            automatic_invitations: None,
            teacher_codes: None,
            spark: None,
            reason: String::new(),
            organization_id: None,
            notifications: None,
        },
    };
    let key = credentials.issue()?;
    let spark = Client {
        id: repo.new_integration_id(),
        school_id: s.id.clone(),
        client_id: "edaya-spark".into(),
        access_class: Access::Read,
        action_scopes: vec![],
        revision: 1,
        key_prefix: key.prefix,
        created_by_subject_id: plan.subject.clone(),
        created_at: s.created_at,
        expires_at: None,
        revoked_at: None,
        last_used_at: None,
        last_failure_at: None,
        request_count: 0,
        failure_count: 0,
        is_active: true,
        spark_managed: true,
    };
    repo.publish_school(plan, &tenant, &spark, &key.digest)?;
    repo.release_creation(plan)
}
