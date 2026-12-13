//! Shared SQL interface, serialization and multi-database operations.
mod codec;
pub(crate) mod delivery;
mod executor;
pub(crate) mod invitations;
mod queries;

pub(crate) use codec::{digest, encode};
pub use executor::Sql;
