//! Communications tested through the HTTP adapter and the school SQL ports.
use super::*;

mod announcements;
mod conversation;

fn profile(kind: Kind, actor: &str, subject: &str) -> Result<Profile> {
    Ok(Profile {
        kind,
        actor_id: ActorId::new(actor)?,
        subject_id: SubjectId::new(subject)?,
        school_id: SchoolId::new("eden")?,
        grants: vec![],
    })
}
