use super::*;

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
            crate::domain::onboarding::link::Send {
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
    levels: &crate::domain::onboarding::curriculum::Selection,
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
        crate::services::Selection {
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
