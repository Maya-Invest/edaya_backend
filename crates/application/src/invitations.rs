use edaya_kernel::{
    Error, Principal, SchoolId,
    contact::Identifier,
    onboarding::{
        Vault,
        claims::{Decision, Transfer},
    },
};
use edaya_school::domain::onboarding::link::{self, Inbox, SessionInvite};

pub trait Ownership {
    type Error: From<Error>;
    async fn apply(&self, plan: &Transfer) -> Result<Decision, Self::Error>;
    async fn finalize(&self, plan: Transfer, decision: Decision) -> Result<Decision, Self::Error>;
}
pub async fn transfer<P: Ownership>(host: &P, plan: Transfer) -> Result<(), P::Error> {
    let decision = host.apply(&plan).await?;
    // Record the decision before reporting a membership rejection.
    Ok(host.finalize(plan, decision).await?.check()?)
}

pub trait Invitations {
    type Error: From<Error>;
    type Accepted;
    async fn contacts(&self, p: &Principal) -> Result<Vec<Identifier>, Self::Error>;
    fn vault(&self) -> Result<impl Vault, Self::Error>;
    async fn locate(
        &self,
        contacts: Vec<String>,
        id: Option<&str>,
    ) -> Result<Vec<SchoolId>, Self::Error>;
    async fn list(&self, school: SchoolId, data: &Inbox)
    -> Result<Vec<SessionInvite>, Self::Error>;
    async fn accept(&self, school: SchoolId, data: &Inbox) -> Result<Self::Accepted, Self::Error>;
}
pub enum Found<T> {
    Accepted(T),
    Missing,
    Page(Vec<SessionInvite>),
}
pub async fn inbox<P: Invitations>(
    host: &P,
    p: &Principal,
    mut data: Inbox,
) -> Result<Found<P::Accepted>, P::Error> {
    if p.teacher_scope.is_some() {
        return Err(Error::Forbidden.into());
    }
    data.addresses = host.contacts(p).await?;
    let vault = host.vault()?;
    let mut contacts = Vec::new();
    for a in &data.addresses {
        if let Some(normal) = link::normalize(a.kind, &a.value) {
            contacts.push(edaya_school::services::onboarding::link::contact_key(
                &vault, a.kind, &normal,
            )?);
        }
    }
    let schools = host.locate(contacts, data.id.as_deref()).await?;
    if data.id.is_some() {
        return match schools.into_iter().next() {
            Some(id) => Ok(Found::Accepted(host.accept(id, &data).await?)),
            None => Ok(Found::Missing),
        };
    }
    let mut page = Vec::new();
    for school in schools {
        page.extend(host.list(school, &data).await?);
    }
    Ok(Found::Page(page))
}

use edaya_kernel::onboarding::claims::Acceptance;
pub enum Claim {
    Accept(Acceptance),
    Resume,
}
impl Claim {
    pub fn begin(
        &self,
        repo: &impl edaya_platform::ports::Administration,
        at: edaya_kernel::Instant,
    ) -> Result<Option<Transfer>, Error> {
        match self {
            Self::Accept(command) => {
                edaya_platform::services::onboarding::claims::accept(repo, command.clone(), at)
            }
            Self::Resume => repo.outstanding(None),
        }
    }
}
/// Commit acceptance before contacting School. Re-entry after interruption
/// uses the outstanding transfer and the very same finalization protocol.
pub async fn ownership<P: Ownership>(
    host: &P,
    begin: impl AsyncFnOnce() -> Result<Option<Transfer>, P::Error>,
) -> Result<(), P::Error> {
    if let Some(plan) = begin().await? {
        transfer(host, plan).await?;
    }
    Ok(())
}

/// Profile invitations share the public inbox with Platform ownership claims.
/// Treat the directory as a routing hint and revalidate tenant status.
pub fn profile_target(
    repo: &impl edaya_platform::ports::Administration,
    lookup: impl FnOnce() -> Result<Option<(SchoolId, String)>, Error>,
) -> Result<Option<(SchoolId, String)>, Error> {
    let target = lookup()?;
    if let Some((id, _)) = &target {
        edaya_platform::services::policies::require_active(repo, id)?;
    }
    Ok(target)
}
pub fn locate_active(
    repo: &impl edaya_platform::ports::Administration,
    lookup: impl FnOnce() -> Result<Vec<SchoolId>, Error>,
) -> Result<Vec<SchoolId>, Error> {
    edaya_platform::services::policies::active_schools(repo, lookup()?)
}
