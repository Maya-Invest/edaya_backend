use crate::domain::access::authorization::Actor;
use crate::domain::*;
use crate::ports::access::{Directory, Profiles};
use crate::{
    ports::people::Catalog,
    services::{academics::teaching, people::staff},
};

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
        .is_some_and(|row| crate::domain::access::authorization::current_staff(profile, &row)))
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
        crate::domain::access::authorization::bind_owner(
            &mut profile,
            &school,
            principal.assurance,
        )?;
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
        crate::domain::access::authorization::bind_guardian(&mut profile, &guardian, children)?;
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
    repo: &(impl Profiles + Catalog),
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
            crate::domain::access::authorization::bind_guardian(&mut profile, &guardian, vec![])?;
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

pub fn school_privileged(
    repo: &impl crate::ports::people::Registry,
    subject: &SubjectId,
    now: Instant,
) -> Result<bool> {
    let school = repo.school_info()?;
    if school.owner_subject_id.as_ref() == Some(subject) {
        return Ok(true);
    }
    for profile in repo
        .profiles(subject)?
        .into_iter()
        .filter(|p| p.kind == Kind::Staff && p.school_id == school.id && &p.subject_id == subject)
    {
        if let Some(staff) = repo.staff(&profile.actor_id)?
            && staff.is_active
            && staff.account_kind == "human"
            && staff.subject_id.as_ref() == Some(subject)
            && staff.school_id == school.id
            && (school.pending_owner_staff_id.as_ref() == Some(&staff.id)
                || repo.elevated(&staff.id, now)?)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Resolve live membership and policy on the same transaction-scoped store.
/// A session for a suspended school never escapes the two inspection methods.
pub struct Scope<'a> {
    pub school: &'a SchoolId,
    pub principal: &'a Principal,
    pub selection: Selection,
    pub policy: &'a edaya_kernel::policy::Effective,
    pub now: Instant,
}
impl<'a> Scope<'a> {
    fn resolve(self, repo: &impl Profiles, inspection: bool) -> Result<Session> {
        if self.school != &self.policy.school_id {
            return Err(Error::Forbidden);
        }
        if let Some(scope) = &self.principal.teacher_scope
            && !super::quick_code::eligible(repo, self.policy, scope, &self.principal.subject)?
        {
            return Err(Error::Unauthorized);
        }
        let session = current_session(repo, self.school, self.principal, self.selection, self.now)?;
        if self.policy.school_id != session.actor.profile().school_id {
            return Err(Error::Forbidden);
        }
        if !inspection && !self.policy.active {
            return Err(Error::Suspended);
        }
        Ok(session)
    }
    pub fn authorize(self, repo: &impl Profiles) -> Result<Session> {
        self.resolve(repo, false)
    }
    pub fn capabilities(self, repo: &impl Profiles) -> Result<&'a edaya_kernel::policy::Effective> {
        let policy = self.policy;
        self.resolve(repo, true)?;
        Ok(policy)
    }
    pub fn manager(self, repo: &impl Profiles) -> Result<edaya_kernel::support::Manager> {
        super::support::manager(repo, &self.resolve(repo, true)?.actor)
    }
    pub fn command<T>(
        self,
        repo: &(impl Profiles + crate::ports::notifications::Notifications),
        apply: impl FnOnce(&Session) -> Result<T>,
    ) -> Result<T> {
        let now = self.now;
        let session = self.authorize(repo)?;
        crate::services::command(repo, now, || apply(&session))
    }
}
