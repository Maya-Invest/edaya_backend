//! Account and session records in the identity database.
mod store;

pub use store::IdentityStore;

pub const SCHEMA: &str = concat!("\n", include_str!("schema/identity.sql"));
