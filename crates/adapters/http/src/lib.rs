#![forbid(unsafe_code)]
//! HTTP boundary shared by the Worker and the native test host.
mod context;
mod error;
mod handlers;
mod request;
mod response;
mod router;
mod security;
mod shared;

pub use context::SchoolStore;
pub use handlers::{
    access::quick_code,
    communications::AuthorizedThread,
    documents::files,
    imports,
    notifications::messaging,
    onboarding::{link, setup as onboarding},
    platform::{self, support},
    timetable::generation as timetable_generation,
};
pub use request::{MobileBuild, SchoolRequest, mobile_build};
pub use response::response;
pub use router::{dispatch, with_delivery};
pub use security::{bearer, invitation};
pub use shared::cache;

/// Map identity denials at the transport boundary, including private replies.
pub fn identity_status(kind: edaya_identity::domain::FailureKind) -> u16 {
    use edaya_identity::domain::FailureKind::*;
    match kind {
        Invalid => 400,
        Unauthenticated => 401,
        Forbidden => 403,
        Missing => 404,
        Conflict => 409,
        UnsupportedFormat => 415,
        RateLimited => 429,
        Unavailable => 503,
    }
}
