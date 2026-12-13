use super::*;
use crate::domain::communications::conversation::*;

pub fn scope(
    actor: &Actor,
    human: bool,
    now: Instant,
) -> Result<crate::domain::communications::conversation::Scope<'_>> {
    let p = actor.profile();
    if p.kind == Kind::Student || (p.kind == Kind::Staff && !human) {
        return Err(Error::Forbidden);
    }
    let staff = |permission| p.kind == Kind::Staff && actor.school_grant(permission);
    Ok(crate::domain::communications::conversation::Scope {
        profile: p,
        now,
        school: staff("SCHOOL_MESSAGES_READ"),
        review: staff("TEACHER_MESSAGES_REVIEW"),
        reply: staff("SCHOOL_MESSAGES_REPLY"),
    })
}
pub fn allowed(
    access: &crate::domain::communications::conversation::Scope<'_>,
    row: &Live,
) -> Result<Actions> {
    let t = &row.thread;
    let p = access.profile;
    let school = t.destination == Destination::School;
    let can_read = match p.kind {
        Kind::Staff => {
            if school {
                access.school
            } else {
                access.review
            }
        }
        Kind::Guardian => row.family && t.guardian_id == p.actor_id,
        Kind::Teacher => row.teaching && t.teacher_id.as_ref() == Some(&p.actor_id),
        Kind::Student => false,
    };
    if t.school_id != p.school_id || !can_read {
        return Err(Error::Forbidden);
    }
    let reason = if !row.family {
        Some("The guardian no longer has family access")
    } else if !school && (p.kind == Kind::Staff || !row.teaching) {
        Some("The original teaching relationship is no longer available")
    } else if school && p.kind == Kind::Staff && !access.reply {
        Some("School reply permission is required")
    } else {
        None
    };
    Ok(Actions {
        reply: reason.is_none(),
        resolve: school && access.reply && p.kind == Kind::Staff,
        reason,
    })
}
