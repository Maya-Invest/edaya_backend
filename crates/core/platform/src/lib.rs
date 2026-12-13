#![forbid(unsafe_code)]
//! Tenant administration and cross-school workflows. The host supplies storage
//! and coordinates school transactions and identity operations.
pub mod domain;
pub mod ports;
pub mod services;
