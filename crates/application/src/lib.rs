#![forbid(unsafe_code)]
pub mod access;
pub mod communications;
pub mod curriculum;
pub mod documents;
pub mod feedback;
pub mod files;
pub mod finance;
pub mod imports;
pub mod intake;
pub mod scheduling;
pub mod school_life;
use edaya_authorization::Actor;
use edaya_domain::*;

pub mod academic;
pub mod accounts;
pub mod assessments;
pub mod calendar;
pub mod claims;
pub mod conversation;
pub mod corrections;
pub mod delivery;
pub mod dispatch;
pub mod grading;
pub mod incidents;
pub mod integration;
pub mod invitation;
pub mod link;
pub mod logbook;
pub mod messaging;
pub mod notifications;
pub mod onboarding;
pub mod placement;
pub mod projection;
pub mod quick_code;
pub mod register;
pub mod reports;
pub mod results;
pub mod staff;
pub mod support;

pub trait Profiles: staff::StaffReads {
    fn guardian(&self, id: &ActorId) -> Result<edaya_domain::family::Guardian>;
    fn linked(&self, id: &ActorId) -> Result<Vec<StudentId>>;
    fn profiles(&self, subject: &SubjectId) -> Result<Vec<Profile>>;
    fn has_year(&self, year: &YearId) -> Result<bool>;
}

#[derive(Default)]
pub struct Selection {
    pub kind: Option<Kind>,
    pub actor_id: Option<ActorId>,
    pub year: Option<YearId>,
}

pub struct Session {
    pub teaching: Option<teaching::Context>,
    pub actor: Actor,
    pub assurance: Assurance,
}

fn has_staff_membership(repo: &impl Profiles, profile: &Profile) -> Result<bool> {
    Ok(repo
        .staff(&profile.actor_id)?
        .is_some_and(|row| edaya_authorization::current_staff(profile, &row)))
}

pub fn current_session(
    repo: &impl Profiles,
    school: &SchoolId,
    principal: &Principal,
    selection: Selection,
    now: Instant,
) -> Result<Session> {
    if let Some(year) = &selection.year
        && !repo.has_year(year)?
    {
        return Err(Error::Forbidden);
    }
    let profiles = repo.profiles(&principal.subject)?.into_iter().filter(|p| {
        selection.kind.is_none_or(|kind| kind == p.kind)
            && selection
                .actor_id
                .as_ref()
                .is_none_or(|id| id == &p.actor_id)
            && principal
                .teacher_scope
                .as_ref()
                .is_none_or(|s| p.kind == Kind::Teacher && p.actor_id == s.teacher_id)
    });
    let prefer_staff = selection.kind.is_none()
        && selection.actor_id.is_none()
        && profiles.clone().any(|p| p.kind == Kind::Staff);
    let mut profiles = profiles.filter(|p| !prefer_staff || p.kind == Kind::Staff);
    let mut profile = profiles.next().ok_or(Error::Forbidden)?;
    if profiles.next().is_some() {
        return Err(Error::Forbidden);
    }
    if profile.kind == Kind::Staff && !has_staff_membership(repo, &profile)? {
        return Err(Error::Forbidden);
    }
    if profile.kind == Kind::Staff {
        let school = repo.school_info()?;
        edaya_authorization::bind_owner(&mut profile, &school, principal.assurance)?;
        if school.owner_subject_id.as_ref() != Some(&principal.subject) {
            staff::bind_grants(
                repo,
                &mut profile,
                selection.year.as_ref(),
                principal.assurance,
            )?;
        }
    }
    if profile.kind == Kind::Guardian {
        let guardian = repo.guardian(&profile.actor_id)?;
        // A disabled portal removes the account's guardian identity entirely.
        // A missing child link on an active profile is checked by require_child.
        if !guardian.has_access {
            return Err(Error::Unauthorized);
        }
        let children = repo.linked(&profile.actor_id)?;
        edaya_authorization::bind_guardian(&mut profile, &guardian, children)?;
    }
    let year = if profile.kind == Kind::Teacher && selection.year.is_none() {
        repo.school_years()?
            .into_iter()
            .find(|y| y.school_id == *school && y.status == "published")
            .map(|y| y.id)
    } else {
        selection.year
    };
    let mut actor = Actor::select(principal, school, profile, year, now)?;
    let teaching = if actor.profile().kind == Kind::Teacher {
        Some(teaching::context(repo, &mut actor, now)?)
    } else {
        None
    };
    Ok(Session {
        teaching,
        actor,
        assurance: principal.assurance,
    })
}
pub mod attendance;
pub mod family;
pub mod platform;
pub trait Directory {
    /// Candidates are routing hints. Only the school can confirm membership.
    fn candidates(&self, subject: &SubjectId) -> Result<Vec<SchoolId>>;
}

pub fn candidate_schools(
    directory: &impl Directory,
    principal: &Principal,
) -> Result<Vec<SchoolId>> {
    let mut rows = directory.candidates(&principal.subject)?;
    if let Some(scope) = &principal.teacher_scope {
        rows.retain(|id| id == &scope.school_id);
    }
    Ok(rows)
}

pub fn identities(
    repo: &(impl Profiles + family::Catalog),
    principal: &Principal,
    now: Instant,
) -> Result<Vec<Identity>> {
    let school = repo.school_info()?;
    let mut out = vec![];
    for mut profile in repo.profiles(&principal.subject)? {
        if profile.kind == Kind::Staff && !has_staff_membership(repo, &profile)? {
            continue;
        }
        if profile.kind == Kind::Guardian {
            let guardian = repo.guardian(&profile.actor_id)?;
            if !guardian.has_access {
                continue;
            }
            edaya_authorization::bind_guardian(&mut profile, &guardian, vec![])?;
        }
        if profile.kind == Kind::Teacher {
            let Some(t) = repo.teachers(Some(&profile.actor_id))?.pop() else {
                continue;
            };
            if !t.is_active
                || t.subject_id.as_ref() != Some(&profile.subject_id)
                || t.school_id != school.id
            {
                continue;
            }
        }
        match Actor::select(principal, &school.id, profile, None, now) {
            Ok(actor) => out.push(Identity {
                kind: actor.profile().kind,
                actor_id: actor.profile().actor_id.clone(),
                school_id: school.id.clone(),
                school_name: school.name.clone(),
                school_short_name: school.short_name.clone().unwrap_or_default(),
            }),
            Err(Error::Forbidden) => continue,
            Err(err) => return Err(err),
        }
    }
    Ok(out)
}

/// Only onboarding narrows discovery to a staff identity. A grants request
/// without selectors must never guess between schools or roles.
pub fn implicit_identity(profiles: Vec<Identity>, onboarding: bool) -> Result<Identity> {
    let mut candidates = profiles
        .into_iter()
        .filter(|p| !onboarding || p.kind == Kind::Staff);
    match (candidates.next(), candidates.next()) {
        (Some(profile), None) => Ok(profile),
        _ => Err(Error::Forbidden),
    }
}

pub fn order_profiles(rows: &mut [Identity]) {
    rows.sort_by_key(|p| match p.kind {
        Kind::Staff => 0,
        Kind::Guardian => 1,
        Kind::Student => 2,
        Kind::Teacher => 3,
    })
}
pub mod dashboard;
pub mod directory;
pub mod home;
pub mod participation;
pub mod people;
pub mod profiles;
pub mod records;
pub mod shell;
pub mod teaching;
