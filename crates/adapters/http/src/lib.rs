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
    documents::files,
    imports,
    notifications::messaging,
    onboarding::{link, setup as onboarding},
    platform::{self, support},
    timetable::generation as timetable_generation,
};
pub use request::SchoolRequest;
pub use response::response;
pub use router::{dispatch, with_delivery};
pub use security::{bearer, invitation};
pub use shared::cache;
