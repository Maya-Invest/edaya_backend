//! Authorization across school and platform boundaries.
use edaya_platform::domain::{
    operators::accounts::{CreateOperator, Diagnostics, Inspect, Prepared, Revoke, Revoked},
    support::{Action, Manager, Permit, View},
};
use edaya_school::domain::{Error, Identity, Principal, SchoolId, SubjectId};

pub trait Support {
    type Error;
    type Output;
    async fn permit(&self) -> Result<Permit, Self::Error>;
    async fn read(&self, permit: Permit) -> Result<View, Self::Error>;
    /// Recheck authority and commit audit before releasing the view.
    async fn finish(self, view: View) -> Result<Self::Output, Self::Error>;
}
pub async fn inspect<S: Support>(support: S) -> Result<S::Output, S::Error> {
    let permit = support.permit().await?;
    let view = if matches!(permit.action, Action::Summary) {
        View::Summary
    } else {
        support.read(permit).await?
    };
    support.finish(view).await
}
pub fn verify_manager(manager: &Manager, school: &SchoolId, p: &Principal) -> Result<(), Error> {
    if &manager.school_id != school || manager.subject != p.subject {
        return Err(Error::Forbidden);
    }
    Ok(())
}
pub trait Directory {
    type Error;
    async fn candidates(&self, p: &Principal) -> Result<Vec<SchoolId>, Self::Error>;
    /// Preserve index order and exclude forbidden schools. Transport failures abort discovery.
    async fn live_profiles(
        &self,
        p: &Principal,
        schools: Vec<SchoolId>,
    ) -> Result<Vec<Identity>, Self::Error>;
}
pub async fn discover<H: Directory>(host: &H, p: &Principal) -> Result<Vec<Identity>, H::Error> {
    let mut candidates = host.candidates(p).await?;
    if let Some(scope) = &p.teacher_scope {
        candidates.retain(|id| id == &scope.school_id);
    }
    let mut profiles = host.live_profiles(p, candidates).await?;
    edaya_school::services::order_profiles(&mut profiles);
    Ok(profiles)
}
pub trait AccountAdministration {
    type Error;
    type Output;
    async fn prepare(&self) -> Result<Prepared, Self::Error>;
    async fn lookup(
        &self,
        email: &str,
        request: Option<&str>,
    ) -> Result<Option<Diagnostics>, Self::Error>;
    async fn linked(&self, subject: &SubjectId) -> Result<Vec<SchoolId>, Self::Error>;
    async fn create(
        self,
        cmd: CreateOperator,
        account: Option<Diagnostics>,
    ) -> Result<Self::Output, Self::Error>;
    async fn finish(
        self,
        cmd: Inspect,
        account: Option<Diagnostics>,
    ) -> Result<Self::Output, Self::Error>;
    async fn revoke(self, cmd: Revoke, operator: SubjectId) -> Result<Revoked, Self::Error>;
}
pub enum AccountResult<T> {
    Completed(Option<Diagnostics>),
    Revoked(Revoked),
    Saved(T),
}
pub async fn administer<H: AccountAdministration>(
    host: H,
) -> Result<AccountResult<H::Output>, H::Error> {
    Ok(match host.prepare().await? {
        Prepared::Completed(prior) => AccountResult::Completed(prior),
        Prepared::Create(cmd) => {
            let account = host.lookup(&cmd.email, None).await?;
            AccountResult::Saved(host.create(cmd, account).await?)
        }
        Prepared::Lookup(cmd) => {
            let mut account = host.lookup(&cmd.email, Some(&cmd.request_id)).await?;
            if let Some(a) = account.as_mut() {
                a.linked_school_ids = host.linked(&a.subject_id).await?;
            }
            AccountResult::Saved(host.finish(cmd, account).await?)
        }
        Prepared::Revoke { command, operator } => {
            AccountResult::Revoked(host.revoke(command, operator).await?)
        }
    })
}

pub async fn privileged<E>(
    candidates: Option<Vec<SchoolId>>,
    mut check: impl AsyncFnMut(SchoolId) -> Result<bool, E>,
) -> Result<bool, E> {
    let Some(schools) = candidates else {
        return Ok(true);
    };
    for school in schools {
        if check(school).await? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Drive a protected request only after the live privileged-subject check.
/// A missing lookup or a denial can never invoke the operation.
pub enum Admission<T> {
    Authorized(T),
    Reauthenticate,
}
pub async fn drive<T, E>(
    require_strong: bool,
    principal: &Principal,
    privileged: impl AsyncFnOnce() -> Result<bool, E>,
    operation: impl AsyncFnOnce() -> Result<T, E>,
) -> Result<Admission<T>, E> {
    if require_strong
        && principal.assurance != edaya_kernel::Assurance::Strong
        && privileged().await?
    {
        return Ok(Admission::Reauthenticate);
    }
    Ok(Admission::Authorized(operation().await?))
}

pub async fn quick_code<T, E>(
    authorize: impl AsyncFnOnce() -> Result<edaya_school::domain::access::quick_code::Request, E>,
    issue: impl AsyncFnOnce(edaya_school::domain::access::quick_code::Request) -> Result<T, E>,
) -> Result<T, E> {
    issue(authorize().await?).await
}

/// A platform administration request may only use the requesting subject's
/// current school mandate, including for ownership and preference changes.
pub async fn manage<T, E: From<Error>>(
    school: &SchoolId,
    principal: &Principal,
    resolve: impl AsyncFnOnce() -> Result<Manager, E>,
    apply: impl AsyncFnOnce(Manager) -> Result<T, E>,
) -> Result<T, E> {
    let manager = resolve().await?;
    verify_manager(&manager, school, principal)?;
    apply(manager).await
}

pub async fn linked_schools<E>(
    candidates: Vec<SchoolId>,
    mut linked: impl AsyncFnMut(&SchoolId) -> Result<bool, E>,
) -> Result<Vec<SchoolId>, E> {
    let mut verified = Vec::new();
    for candidate in candidates {
        if linked(&candidate).await? {
            verified.push(candidate);
        }
    }
    Ok(verified)
}

pub fn unrestricted(principal: &Principal) -> Result<(), Error> {
    if principal.teacher_scope.is_some() {
        return Err(Error::Forbidden);
    }
    Ok(())
}

pub fn select_school(principal: &Principal, selected: Option<SchoolId>) -> Result<SchoolId, Error> {
    let scope = principal.teacher_scope.as_ref();
    let school = selected
        .or_else(|| scope.map(|s| s.school_id.clone()))
        .ok_or(Error::Forbidden)?;
    if school.as_str().len() > 256 || scope.is_some_and(|s| s.school_id != school) {
        return Err(Error::Forbidden);
    }
    Ok(school)
}

pub async fn implicit(
    principal: &Principal,
    provided: bool,
    grants: bool,
    onboarding: bool,
    discover: impl AsyncFnOnce() -> Result<Vec<Identity>, Error>,
) -> Result<Option<Identity>, Error> {
    if provided || (!grants && !onboarding) || principal.teacher_scope.is_some() {
        return Ok(None);
    }
    edaya_school::services::implicit_identity(discover().await?, onboarding).map(Some)
}

/// Observe the *final* transaction outcome. Failed attempts must survive
/// rollback, and an unavailable audit store cannot mask the original denial.
pub fn audit_rollback<T>(
    repo: &dyn edaya_platform::ports::Operators,
    audit: Option<(SubjectId, &'static str)>,
    outcome: &Result<T, Error>,
    now: edaya_kernel::Instant,
) -> Result<(), Error> {
    if let (Some((subject, action)), Err(error)) = (audit, outcome)
        && !matches!(error, Error::Unauthorized)
    {
        repo.log_attempt(
            &subject,
            action,
            matches!(error, Error::Forbidden | Error::Suspended),
            now,
        )?;
    }
    Ok(())
}

pub fn permissions() -> edaya_kernel::Result<serde_json::Value> {
    serde_json::from_str(include_str!("../../../data/catalogs/permissions.json"))
        .map_err(|_| Error::Storage)
}
pub fn rules() -> edaya_kernel::Result<edaya_school::domain::access::Rules> {
    serde_json::from_value(permissions()?).map_err(|_| Error::Storage)
}
