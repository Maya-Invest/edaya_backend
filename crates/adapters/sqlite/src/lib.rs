#![forbid(unsafe_code)]
//! SQLite implementations shared by the native and Durable Object drivers.
//! Stores run against the transaction supplied by their host.

mod common;

#[cfg(feature = "demo-history")]
mod fixtures;
pub mod identity;
pub mod platform;
mod school;

pub use common::Sql;

#[cfg(feature = "demo-history")]
pub use fixtures::demo;
pub use school::{InitialSchool, SCHEMA, Store, projection};
