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
