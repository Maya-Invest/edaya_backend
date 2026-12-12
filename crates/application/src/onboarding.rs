//! The platform reserves the creation invitation. The school commits the full
//! draft and its receipt together before the platform publishes membership.
use crate::{
    Profiles, current_session, integration::Credentials, link::Issuer, platform::Administration,
    staff::StaffWrites,
};
use edaya_authorization::Actor;
use edaya_domain::{
    catalog::*,
    integration::{Access, Client},
    invitation::{Purpose, State},
    onboarding::{curriculum::*, *},
    platform::{SchoolPolicy, Tenant},
    *,
};

pub trait Admissions: Administration {
    fn reservation(
        &self,
        invitation: Option<&str>,
        school: Option<&SchoolId>,
    ) -> Result<Option<Admission>>;
    fn reserve_creation(&self, plan: &Admission) -> Result<()>;
    fn release_creation(&self, plan: &Admission) -> Result<()>;
    fn publish_school(
        &self,
        plan: &Admission,
        tenant: &Tenant,
        spark: &Client,
        hash: &str,
    ) -> Result<()>;
    fn project_completed(&self, school: &SchoolId, subject: &SubjectId) -> Result<()>;
}
pub struct Applicant<'a> {
    pub principal: &'a Principal,
    pub email: Option<String>,
    pub selected: Option<SchoolId>,
    pub digest: String,
}
pub fn admit(
    repo: &impl Admissions,
    caller: Applicant<'_>,
    cmd: &Command,
    now: Instant,
) -> Result<Admission> {
    let p = caller.principal;
    if p.teacher_scope.is_some() || p.assurance == Assurance::Standard {
        return Err(Error::Forbidden);
    }
    let reg = &cmd.registration;
    let mut school = reg.id.clone();
    let selected = cmd.draft.is_some() && caller.selected.is_some() && caller.selected == school;
    let mut invitation = reg.creation_invitation_id.clone();
    let mut consumed = false;
    if selected
        && repo
            .tenant(school.as_ref().ok_or(Error::Forbidden)?)?
            .is_some()
    {
        invitation = None;
    } else {
        if cmd.draft.is_some() && invitation.is_none() {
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
            if cmd.draft.is_some() && school != row.school_id {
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
    created: &Created,
    credentials: &impl Credentials,
) -> Result<()> {
    let s = &created.school;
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
        if created.result.is_some() {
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
    let complete = created.result.is_some();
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
pub trait Setup: Profiles + StaffWrites {
    fn initialized(&self) -> Result<Option<School>>;
    fn create(
        &self,
        school: &School,
        owner: &StaffMember,
        profile: &Profile,
        plan: &Admission,
    ) -> Result<()>;
    fn original_admission(&self) -> Result<Option<String>>;
    fn receipt(&self, plan: &Admission, request: &str) -> Result<Option<Provisioned>>;
    fn record(&self, plan: &Admission, request: &str, result: &Provisioned) -> Result<()>;
    fn save_calendar(&self, year: &AcademicYear, periods: &[Period]) -> Result<()>;
    fn install(&self, structure: &Structure) -> Result<()>;
    fn apply_preset(&self, staff: &StaffMember, year: &YearId, preset: &Preset) -> Result<()>;
}
pub fn complete(repo: &impl Setup, actor: &Actor, now: Instant) -> Result<Onboarding> {
    let mut row = crate::shell::member(repo, actor, &actor.profile().actor_id)?;
    if row.account_kind != "human" || !row.is_active {
        return Err(Error::Forbidden);
    }
    row.onboarding_max_reached_step = Some(4);
    row.onboarding_wizard_completed_at.get_or_insert(now);
    repo.store_member(&row)?;
    crate::shell::onboarding(repo, actor)
}
pub fn invite(
    repo: &impl Setup,
    actor: &Actor,
    issuer: &Issuer<'_>,
    roles: &Roles,
    mut invites: Vec<Invite>,
) -> Result<StaffSummary> {
    let mut result = StaffSummary::default();
    if invites.is_empty() {
        return Ok(result);
    }
    let school = repo.school_info()?;
    actor.require_staff(&school.id)?;
    if !actor.school_grant("ACCESS_CONTROL_MANAGE") {
        return Err(Error::Forbidden);
    }
    let members = repo.members()?;
    let owner = members
        .iter()
        .find(|m| m.owner(&school))
        .and_then(|m| m.email.as_deref());
    check_invites(&mut invites, roles, owner)?;
    let years = repo.school_years()?;
    let year = years
        .iter()
        .find(|y| y.status == "published")
        .or_else(|| years.first())
        .ok_or_else(|| conflict("STAFF_INVITE_ACADEMIC_YEAR_REQUIRED"))?;
    let mut identifiers = members
        .iter()
        .filter_map(|m| m.identifier.clone())
        .collect::<std::collections::HashSet<_>>();
    for invite in invites {
        let preset = roles
            .get(&invite.role)
            .ok_or_else(|| conflict("STAFF_INVITE_INVALID_ROLE"))?;
        let staff = invite.member(
            ActorId::new(&repo.generate_id())?,
            school.id.clone(),
            issuer.now,
        )?;
        if staff
            .identifier
            .clone()
            .is_some_and(|k| !identifiers.insert(k))
        {
            return Err(conflict("IDENTIFIER_UNAVAILABLE"));
        }
        repo.store_member(&staff)?;
        repo.apply_preset(&staff, &year.id, preset)?;
        issuer.issue(
            repo,
            actor,
            link::Send {
                kind: Kind::Staff,
                target_id: staff.id,
                contact_channel: Some(messaging::Medium::Email),
                contact_value: invite.email,
                locale: None,
                phone_method: None,
            },
        )?;
        result.invited_count += 1;
        result.permission_assignments_ensured += preset.permissions.len();
    }
    Ok(result)
}
fn ensure_calendar(
    repo: &impl Setup,
    school: &SchoolId,
    calendar: &CalendarDraft,
    now: Instant,
) -> Result<(AcademicYear, String)> {
    let (mut year, mut periods) = calendar.build(school, now, || repo.generate_id())?;
    let years = repo.school_years()?;
    let mut matches = years.iter().filter(|row| row.name == year.name);
    if let Some(existing) = matches.next() {
        if existing.start_date != year.start_date
            || existing.end_date != year.end_date
            || matches.next().is_some()
        {
            return Err(conflict("ACADEMIC_CALENDAR_CONFLICT"));
        }
        year = existing.clone();
        for p in &mut periods {
            p.academic_year_id = year.id.clone()
        }
        let mut old = repo
            .periods()?
            .into_iter()
            .filter(|p| p.academic_year_id == year.id)
            .collect::<Vec<_>>();
        old.sort_by_key(|p| p.start_date);
        if !old.is_empty() {
            if old.len() != periods.len()
                || old.iter().zip(&periods).any(|(a, b)| {
                    a.name != b.name
                        || a.start_date != b.start_date
                        || a.end_date != b.end_date
                        || a.period_type != b.period_type
                })
            {
                return Err(conflict("ACADEMIC_CALENDAR_CONFLICT"));
            }
            for p in &mut old {
                p.is_published = true
            }
            periods = old
        }
    } else if years.iter().any(|y| y.status == "published") {
        return Err(conflict("ACADEMIC_YEAR_ALREADY_PUBLISHED"));
    }
    let first = periods
        .first()
        .ok_or_else(|| conflict("ACADEMIC_PERIOD_REQUIRED"))?
        .id
        .clone();
    repo.save_calendar(&year, &periods)?;
    Ok((year, first))
}
pub fn apply_structure(
    repo: &impl Setup,
    actor: &Actor,
    dataset: &Dataset,
    levels: &edaya_domain::onboarding::curriculum::Selection,
    year: Option<YearId>,
    now: Instant,
) -> Result<Counts> {
    actor.require_staff(&actor.profile().school_id)?;
    if !actor.school_grant("ACADEMIC_PROGRAM_MANAGE") {
        return Err(Error::Forbidden);
    }
    dataset.resolve(levels)?;
    if !repo.grades()?.is_empty() {
        return Err(conflict("STRUCTURE_ALREADY_CONFIGURED"));
    }
    let years = repo.school_years()?;
    let year = if let Some(id) = year {
        years.iter().find(|r| r.id == id)
    } else {
        years
            .iter()
            .find(|r| r.status == "published")
            .or_else(|| years.first())
    }
    .ok_or_else(|| conflict("NO_ACADEMIC_YEAR"))?;
    if !repo
        .periods()?
        .iter()
        .any(|p| p.academic_year_id == year.id)
    {
        if !actor.school_grant("SCHOOL_CONFIGURE") {
            return Err(Error::Forbidden);
        }
        if year.status == "archived" {
            return Err(conflict("ACADEMIC_YEAR_ARCHIVED"));
        }
        let periods = dataset.fallback_periods(levels, year, now, || repo.generate_id())?;
        repo.save_calendar(year, &periods)?;
    }
    let graph = dataset.build(levels, year, now, || repo.generate_id())?;
    repo.install(&graph)?;
    Ok(graph.counts())
}

pub struct SetupContext<'a> {
    pub principal: &'a Principal,
    pub plan: &'a Admission,
    pub issuer: Issuer<'a>,
    pub roles: &'a Roles,
    pub dataset: &'a Dataset,
    pub clock: fn() -> Instant,
}
pub fn execute(repo: &impl Setup, c: SetupContext<'_>, cmd: Command) -> Result<Created> {
    let p = c.principal;
    let plan = c.plan;
    let now = c.issuer.now;
    let policy = c.issuer.policy.ok_or(Error::Forbidden)?;
    if !policy.active {
        return Err(Error::Suspended);
    }
    if p.subject != plan.subject
        || p.teacher_scope.is_some()
        || p.assurance == Assurance::Standard
        || policy.school_id != plan.school
        || cmd
            .registration
            .id
            .as_ref()
            .is_some_and(|v| v != &plan.school && cmd.draft.is_some())
    {
        return Err(Error::Forbidden);
    }
    let mut phases = Vec::new();
    let mut at = now;
    let mut track = |phase: &str| {
        let end = (c.clock)();
        phases.push(Phase {
            phase: phase.into(),
            ms: (end - at).num_milliseconds().max(0),
        });
        at = end;
    };
    let school = if let Some(s) = repo.initialized()? {
        if s.id != plan.school
            || s.owner_subject_id.as_ref() != Some(&plan.subject)
            || (!plan.existing && repo.original_admission()?.as_ref() != Some(&plan.id))
        {
            return Err(conflict("ONBOARDING_ID_ALREADY_USED"));
        }
        s
    } else {
        if plan.existing || plan.invitation.is_none() {
            return Err(Error::Forbidden);
        }
        let school = cmd.registration.school(plan, now)?;
        let owner = cmd.registration.owner(plan, now)?;
        let profile = Profile {
            subject_id: plan.subject.clone(),
            school_id: school.id.clone(),
            actor_id: owner.id.clone(),
            kind: Kind::Staff,
            grants: vec![],
        };
        repo.create(&school, &owner, &profile, plan)?;
        track("registerSchool");
        school
    };
    let session = current_session(
        repo,
        &school.id,
        p,
        crate::Selection {
            kind: Some(Kind::Staff),
            ..Default::default()
        },
        now,
    )?;
    let actor = &session.actor;
    let Some(draft) = cmd.draft else {
        return Ok(Created {
            school,
            result: None,
        });
    };
    if let Some(mut result) = repo.receipt(plan, &draft.request)? {
        result.replayed = Some(true);
        return Ok(Created {
            school,
            result: Some(result),
        });
    }
    if !plan.existing {
        track("resolveOwnerActor")
    }
    c.dataset.resolve(&draft.levels)?;
    let (year, period_id) = ensure_calendar(repo, &school.id, &draft.calendar, now)?;
    track("ensureAcademicStructure");
    let structure = if repo.grades()?.is_empty() {
        let graph = c
            .dataset
            .build(&draft.levels, &year, now, || repo.generate_id())?;
        track("structure.curriculum");
        repo.install(&graph)?;
        track("structure.classMirrors");
        let counts = graph.counts();
        track("structure.reportCards");
        Some(counts)
    } else {
        None
    };
    let staff = invite(repo, actor, &c.issuer, c.roles, draft.invites)?;
    if staff.invited_count > 0 {
        track("inviteStaffMembers")
    }
    let status = complete(repo, actor, now)?;
    track("completeWizard");
    let result = Provisioned {
        school_id: school.id.clone(),
        year_id: year.id,
        period_id,
        structure,
        staff,
        status,
        phases,
        replayed: None,
    };
    repo.record(plan, &draft.request, &result)?;
    Ok(Created {
        school,
        result: Some(result),
    })
}
