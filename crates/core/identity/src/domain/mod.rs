//! Account invariants and the errors exposed to callers.
mod errors;
mod identifiers;
pub(crate) mod session;

pub(crate) use errors::{EXHAUSTED, INVALID, INVALID_CODE, bad};
pub use errors::{FailureKind, Fault, REAUTH, Result, STORAGE, error_code};
pub(crate) use identifiers::{identifiers, normalize, typed};

pub use identifiers::PHONE_PREFIXES;
