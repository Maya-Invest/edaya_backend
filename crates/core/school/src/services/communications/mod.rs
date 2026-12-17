//! Announcements, conversations and communication settings.

use crate::{
    domain::{
        academics::catalog::StaffMember, access::authorization::Actor, communications::*,
        notifications::dispatch, *,
    },
    ports::communications::Communications,
};

mod announcements;
pub mod conversation;
mod settings;

use settings::{allow, manage};

pub use announcements::{
    add, announcements, archive, draft, edit, publish, remove, remove_target, targets,
};
pub use settings::{change, contact, preview, settings};

pub fn preview_context(
    repo: &impl Communications,
    actor: &Actor,
    input: &PreviewInput,
) -> Result<School> {
    settings(repo, actor)?;
    input.validate()?;
    repo.school_info()
}
