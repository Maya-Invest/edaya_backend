use super::*;
use crate::ports::{Policies, Tenants};

impl<R: Administration> Platform<'_, R> {
    pub fn settings(&self) -> Result<SystemSettings> {
        self.access.require(&["PLATFORM_SETTINGS_READ"])?;
        self.repo.settings()
    }

    pub fn change(&self, input: Change, now: Instant) -> Result<Changed> {
        if let Change::Operator(update) = &input {
            crate::domain::operators::validate_permissions(&update.permissions)?;
        }
        input.validate()?;
        let permission = match &input {
            Change::Retry(_) => "PLATFORM_OPERATIONS_RETRY",
            Change::Organization(_) => "PLATFORM_ORGANIZATION_MANAGE",
            Change::School(_) => "PLATFORM_SCHOOL_MANAGE",
            Change::Settings(_) => "PLATFORM_SETTINGS_MANAGE",
            Change::Operator(_) => "PLATFORM_USER_MANAGE",
        };
        self.access.require(&[permission])?;
        if let Some(saved) = self.repo.previous_change(self.me(), &input)? {
            return Ok(saved);
        }
        let result = match &input {
            Change::Retry(cmd) => {
                if self
                    .repo
                    .tenant(&cmd.school_id)?
                    .is_some_and(|s| !s.policy.active)
                {
                    return Err(Error::Conflict("SCHOOL_SUSPENDED","School access is suspended. Account and owner support access remain available.".into()));
                }
                self.repo
                    .job(&cmd.id)?
                    .ok_or_else(Retry::unavailable)?
                    .check_retry(cmd)?;
                Changed::Retried(cmd.id.clone())
            }
            Change::Organization(update) => {
                let previous = self.repo.organization(&update.id)?;
                let occupied = update.organization.archived && self.repo.has_schools(&update.id)?;
                Changed::Organization(update.save(previous.as_ref(), occupied, now)?)
            }
            Change::School(update) => {
                if self.repo.outstanding(Some(&update.school_id))?.is_some() {
                    return Err(Error::Conflict(
                        "ADMIN_REVISION_CONFLICT",
                        "School ownership is changing".into(),
                    ));
                }
                let school = self.repo.tenant(&update.school_id)?.ok_or_else(|| {
                    Error::Conflict("SCHOOL_NOT_FOUND", "School not found".into())
                })?;
                let org = match &update.organization_id {
                    Some(id) => self.repo.organization(id)?,
                    None => None,
                };
                let next = school.revise(update, org.as_ref())?;
                let effective = next.effective(&self.repo.settings()?);
                Changed::School(Box::new(next), effective)
            }
            Change::Settings(update) => Changed::Settings(self.repo.settings()?.update(update)?),
            Change::Operator(update) => {
                let users = self.repo.operators()?;
                let target = users.iter().find(|u| u.id == update.id).ok_or_else(|| {
                    Error::Conflict("PLATFORM_USER_NOT_FOUND", "Operator not found".into())
                })?;
                self.access.delegate(&target.id, &update.permissions)?;
                let next = target.update(update, now)?;
                if !users
                    .iter()
                    .filter(|u| u.id != target.id)
                    .chain(std::iter::once(&next))
                    .any(|u| {
                        u.is_active && u.permissions.iter().any(|p| p == "PLATFORM_USER_MANAGE")
                    })
                {
                    return Err(Error::Conflict(
                        "PLATFORM_LAST_MANAGER",
                        "Keep at least one active operator manager".into(),
                    ));
                }
                Changed::Operator(next)
            }
        };
        self.repo.commit_change(self.me(), &input, &result, now)?;
        Ok(result)
    }
}

/// Only the school adapter may consume this projection, after verifying the school
/// name on the selected object. The platform has no access to school records.
pub fn capabilities(repo: &(impl Tenants + Policies), id: &SchoolId) -> Result<Effective> {
    capabilities_with_settings(repo, id, &repo.settings()?)
}

fn capabilities_with_settings(
    repo: &impl Tenants,
    id: &SchoolId,
    settings: &SystemSettings,
) -> Result<Effective> {
    match repo.tenant(id)? {
        Some(tenant) => Ok(tenant.effective(settings)),
        None => Ok(SchoolPolicy {
            active: true,
            automatic_invitations: None,
            teacher_codes: None,
            spark: None,
            organization_id: None,
            notifications: None,
            reason: String::new(),
        }
        .effective(id.clone(), 0, settings)),
    }
}

pub fn preferences(
    repo: &(impl Tenants + Policies),
    p: &Principal,
    m: crate::domain::support::Manager,
    cmd: Option<PreferenceChange>,
    at: Instant,
) -> Result<PreferenceView> {
    if p.teacher_scope.is_some() || p.subject != m.subject {
        return Err(Error::Forbidden);
    }
    let mut tenant = repo.tenant(&m.school_id)?.ok_or(Error::Forbidden)?;
    if !tenant.policy.active {
        return Err(Error::Suspended);
    }
    let owner = tenant.owner_subject_id.as_ref() == Some(&p.subject);
    if !owner
        && (!m.configure
            || cmd
                .as_ref()
                .is_some_and(|c| c.preferences.notifications.is_some()))
    {
        return Err(Error::Forbidden);
    }
    let settings = repo.settings()?;
    let Some(mut change) = cmd else {
        return Ok(tenant.preferences(&settings));
    };
    change.request_id = change.request_id.trim().into();
    if change.request_id.is_empty() || change.request_id.encode_utf16().count() > 200 {
        return Err(Error::Invalid("Invalid request identifier"));
    }
    if let Some(previous) = repo.preference_replay(&m, &change)? {
        return Ok(previous);
    }
    tenant.change_preferences(&change, &settings)?;
    let result = tenant.preferences(&settings);
    repo.save_preferences(&m, &change, &tenant, &result, at)?;
    Ok(result)
}

/// A reserved school is unavailable to ordinary callers until publication.
pub fn published_policy(
    repo: &impl crate::ports::onboarding::Admissions,
    id: &SchoolId,
) -> Result<Effective> {
    let mut policy = capabilities(repo, id)?;
    if repo.reservation(None, Some(id))?.is_some() {
        policy.active = false;
    }
    Ok(policy)
}
pub fn require_active(repo: &impl Administration, id: &SchoolId) -> Result<Effective> {
    let policy = capabilities(repo, id)?;
    if !policy.active {
        return Err(Error::Conflict(
            "SCHOOL_SUSPENDED",
            "School access is suspended".into(),
        ));
    }
    Ok(policy)
}
pub fn active_schools(repo: &impl Administration, schools: Vec<SchoolId>) -> Result<Vec<SchoolId>> {
    if schools.is_empty() {
        return Ok(schools);
    }
    let settings = repo.settings()?;
    let mut active = vec![];
    for school in schools {
        if capabilities_with_settings(repo, &school, &settings)?.active {
            active.push(school);
        }
    }
    Ok(active)
}
pub fn queued_invitations<T>(
    repo: &impl Policies,
    pending: impl FnOnce() -> Result<Vec<T>>,
) -> Result<Vec<T>> {
    if repo.settings()?.settings.account_invitations_enabled {
        pending()
    } else {
        Ok(vec![])
    }
}

pub fn teacher_codes_enabled(repo: &impl Policies) -> Result<bool> {
    Ok(repo.settings()?.settings.teacher_codes_enabled)
}
