//! Platform-wide data, school discovery and administrative operations.
mod accounts;
mod administration;
mod bootstrap;
mod claims;
mod directory;
mod dispatch;
mod integrations;
mod invitations;
mod links;
mod messaging;
mod monitoring;
mod onboarding;
mod projections;
mod store;
mod support;

pub use bootstrap::{InitialPlatform, bootstrap, bootstrap_verified};
pub use store::PlatformStore;

mod schema;
pub use schema::SCHEMA;
