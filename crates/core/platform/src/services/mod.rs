//! Workflows within a platform transaction.
use crate::{domain::*, ports::Administration};

pub mod integrations;
pub mod monitoring;
pub mod onboarding;
pub mod operators;
pub mod policies;
pub mod projections;
pub mod support;
pub mod tenants;

pub use monitoring::{Attention, Metrics, Trend};
pub use policies::{capabilities, preferences};
pub use tenants::SchoolPage;

pub struct Platform<'a, R> {
    repo: &'a R,
    access: PlatformAccess,
}

impl<'a, R: Administration> Platform<'a, R> {
    pub fn open(repo: &'a R, principal: &Principal) -> Result<Self> {
        let user = repo
            .operator(&principal.subject)?
            .ok_or(Error::Unauthorized)?;
        Ok(Self {
            repo,
            access: PlatformAccess::bind(principal, user)?,
        })
    }

    pub fn me(&self) -> &Operator {
        self.access.operator()
    }
}
