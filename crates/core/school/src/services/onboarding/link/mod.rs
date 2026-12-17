use crate::domain::access::authorization::Actor;
use crate::domain::{
    notifications::messaging::Medium,
    onboarding::{
        claims::{Acceptance, Review},
        link::{Status, *},
    },
    *,
};
use crate::ports::onboarding::Local;
use crate::ports::{
    academics::TeachingWrites,
    onboarding::Vault,
    people::{Registry, StaffWrites},
};
use edaya_kernel::policy::Effective;

mod acceptance;
mod delivery;
mod issuance;

pub use acceptance::{accept, accept_guardian, link_subject, list, review, revoke};
use acceptance::{by_id, recipient};
pub use delivery::{claim, complete};
use issuance::target;
pub use issuance::{Issuer, authorize, contact_key};

pub fn messaging_methods<'a>(
    session: &crate::services::Session,
    issuer: &'a Issuer<'_>,
) -> Result<&'a communications::DeliveryMethods> {
    authorize(&session.actor, "SCHOOL_LIFECYCLE_MANAGE")?;
    if session.assurance == Assurance::Standard {
        return Err(Error::Forbidden);
    }
    Ok(&issuer.methods)
}
pub fn phone_options(
    repo: &impl Local,
    actor: &Actor,
    issuer: &Issuer<'_>,
    destination: Option<&str>,
) -> Result<(bool, Vec<communications::Method>)> {
    authorize(actor, "ACCESS_CONTROL_MANAGE")?;
    if destination.is_some_and(|s| s.encode_utf16().count() > 32) {
        return Err(Error::Invalid("Invalid destination"));
    }
    Ok((
        issuer.methods.email,
        issuer.methods.invitations(&repo.invitation_catalog()?),
    ))
}
