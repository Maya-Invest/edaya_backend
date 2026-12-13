//! Reserve school creation and publish only the verified school summary.
use crate::domain::{ActorId, Instant, SchoolId, SubjectId};
pub use edaya_kernel::onboarding::{Admission, claims, conflict, replay_conflict};

pub mod invitation;

/// The platform only needs the identifiers from the validated school draft.
pub struct Application {
    pub id: Option<SchoolId>,
    pub owner_staff_id: Option<ActorId>,
    pub creation_invitation_id: Option<String>,
    pub has_draft: bool,
}

/// Details returned by the school after the setup transaction commits.
pub struct Publication {
    pub id: SchoolId,
    pub owner_subject_id: Option<SubjectId>,
    pub name: String,
    pub short_name: Option<String>,
    pub country: Option<String>,
    pub city: Option<String>,
    pub created_at: Instant,
    pub completed: bool,
}
