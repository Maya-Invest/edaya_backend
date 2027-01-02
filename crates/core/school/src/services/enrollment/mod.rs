//! Placement, promotion and subject participation.

pub mod participation;
pub mod placement;

use crate::{
    domain::{access::authorization::Actor, *},
    ports::{enrollment::Subjects, finance::Finance, notifications::Notifications},
    services::finance,
};

/// Public placement commands. Bulk imports compose the lower-level placement
/// primitives separately and keep their original billing policy.
pub enum Change {
    Enroll(Enroll),
    Close(CloseEnrollment),
    Transfer(Transfer),
    Graduate(Graduate),
    Promote(Promotion),
}

/// Run the complete change against one transaction-scoped store.
pub fn change(
    repo: &(impl Subjects + Finance + Notifications),
    actor: &Actor,
    cmd: Change,
    now: Instant,
) -> Result<Enrollment> {
    super::command(repo, now, || {
        let row = match cmd {
            Change::Enroll(c) => match placement::enroll(repo, actor, c, now)? {
                placement::Admission::Created(row) => row,
                placement::Admission::Existing(row) => return Ok(row),
            },
            Change::Close(c) => placement::close(repo, actor, c, now)?,
            Change::Transfer(c) => placement::transfer(repo, actor, c, now)?,
            Change::Graduate(c) => placement::graduate(repo, actor, c, now)?,
            Change::Promote(c) => placement::promote(repo, actor, c, now)?,
        };
        finance::student_changed(
            repo,
            actor,
            &row.student_id,
            &row.academic_year_id,
            "enrollment_changed",
            now,
        )?;
        Ok(row)
    })
}
