#![forbid(unsafe_code)]
//! Inbound use cases spanning transactions, external effects or business cores.
//! Ports are statically dispatched and may borrow a single-threaded Wasm host.
#![allow(async_fn_in_trait)]
pub mod access;
pub mod delivery;
pub mod documents;
pub mod entities;
pub mod feedback;
pub mod files;
pub mod identity;
pub mod imports;
pub mod invitations;
pub mod jobs;
pub mod messaging;
pub mod onboarding;
pub mod platform;
pub mod projections;
pub mod school;
pub mod timetable;

fn checksum(bytes: impl AsRef<[u8]>) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(bytes))
}
