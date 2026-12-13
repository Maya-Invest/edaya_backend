//! Reserve admission before school setup. Publish membership once the school commits.
mod admission;
pub mod claims;
pub mod invitation;
pub use admission::{Applicant, admit, publish};
