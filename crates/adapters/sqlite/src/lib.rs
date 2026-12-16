#![forbid(unsafe_code)]
//! SQLite implementations shared by the native and Durable Object drivers.
//! Stores run against the transaction supplied by their host.

mod common;
pub use common::dispatch;

#[cfg(feature = "demo-history")]
mod fixtures;
pub mod identity;
pub mod partition;
pub mod platform;
mod school;

pub use common::Sql;

#[cfg(feature = "demo-history")]
pub use fixtures::demo;
pub use school::{InitialSchool, SCHEMA, Store, projection};

/// Generate the same identifiers for sessions planned with or without a Store.
pub fn generate_id() -> String {
    uuid::Uuid::new_v4().to_string()
}
