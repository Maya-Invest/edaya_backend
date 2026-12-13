//! Storage and credential contracts required by platform operations.
pub mod integrations;
pub mod monitoring;
pub mod onboarding;
pub mod operators;
pub mod policies;
pub mod projections;
pub mod support;
pub mod tenants;

pub use integrations::{Credentials, Integrations};
pub use monitoring::Monitoring;
pub use operators::{Ledger, Operators};
pub use policies::Policies;
pub use projections::{LanguageQueue, LanguageStore, PlatformChanges};
pub use support::Cases;
pub use tenants::Tenants;

/// A single, host-supplied platform transaction.
pub trait Administration:
    Operators
    + Tenants
    + Policies
    + Monitoring
    + edaya_kernel::delivery::inspection::InspectionStore
    + Ledger
    + Integrations
    + Cases
    + onboarding::InvitationStore
    + onboarding::Claims
{
}
