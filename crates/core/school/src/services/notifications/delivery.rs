use crate::domain::access::authorization::Actor;
use crate::domain::{notifications::delivery::*, *};
use crate::ports::notifications::{Deliveries, InboxPage, InspectionStore};

use edaya_kernel::delivery::inspection::{detail, list};

fn logs(actor: &Actor) -> Result<()> {
    actor.require_staff(&actor.profile().school_id)?;
    if !actor.school_grant("NOTIFICATION_LOG_READ") {
        return Err(Error::Forbidden);
    }
    Ok(())
}
pub fn school_list(repo: &impl InspectionStore, actor: &Actor, mut q: Filter) -> Result<Page> {
    logs(actor)?;
    q.school_id = Some(actor.profile().school_id.clone());
    list(repo, &q)
}
pub fn school_detail(repo: &impl Deliveries, actor: &Actor, mut q: Lookup) -> Result<Inspection> {
    logs(actor)?;
    q.school_id = Some(actor.profile().school_id.clone());
    let item = detail(repo, &q)?;
    let s = &item.message.summary;
    let reveal = match (s.recipient_kind, &s.recipient_id) {
        (Some(Kind::Staff), Some(id)) => {
            (actor.school_grant("STAFF_READ") || *id == actor.profile().actor_id)
                && repo.staff(id)?.is_some_and(|m| m.school_id == s.school_id)
        }
        (Some(Kind::Teacher), Some(id)) => {
            actor.school_grant("STAFF_READ")
                && repo
                    .teachers(Some(id))?
                    .iter()
                    .any(|row| row.school_id == s.school_id)
        }
        (Some(Kind::Guardian), Some(id)) => {
            actor.school_grant("PARENT_READ")
                && repo
                    .registered_guardian(id)?
                    .is_some_and(|r| r.school_id == s.school_id)
        }
        (Some(Kind::Student), Some(id)) => {
            actor.school_grant("STUDENT_READ")
                && repo
                    .registered_student(&StudentId::new(id.as_str())?)?
                    .is_some_and(|r| r.school_id == s.school_id)
        }
        _ => false,
    };
    Ok(item.inspect(reveal))
}
pub fn messages(repo: &impl Deliveries, actor: &Actor) -> Result<Vec<Message>> {
    let p = actor.profile();
    let broad = p.kind == Kind::Staff && actor.school_grant("COMMUNICATION_READ");
    if !broad
        && !matches!(p.kind, Kind::Teacher | Kind::Guardian | Kind::Student)
        && !actor.school_grant("PERSONAL_COMMUNICATIONS_READ")
    {
        return Err(Error::Forbidden);
    }
    repo.messages(&p.school_id, (!broad).then_some(p))
}
pub fn inbox(
    repo: &impl Deliveries,
    actor: &Actor,
    limit: u32,
    after: Option<(Instant, String)>,
) -> Result<InboxPage> {
    if !matches!(actor.profile().kind, Kind::Guardian | Kind::Teacher) {
        return Err(Error::Forbidden);
    }
    if !(1..=100).contains(&limit) || after.as_ref().is_some_and(|(_, id)| id.is_empty()) {
        return Err(Error::Invalid("Invalid inbox query"));
    }
    repo.inbox(actor.profile(), limit, after)
}
pub fn read(repo: &impl Deliveries, actor: &Actor, q: Read, now: Instant) -> Result<Message> {
    let mut row = repo
        .delivery(&q.delivery_id)?
        .ok_or(Error::Forbidden)?
        .message;
    if !belongs_to(&row, actor.profile())
        || actor.profile().kind == Kind::Staff
            && !actor.school_grant("PERSONAL_COMMUNICATIONS_READ")
    {
        return Err(Error::Forbidden);
    }
    if mark_read(&mut row, q.read_at.unwrap_or(now)) {
        repo.update_delivery(&row)?
    }
    Ok(row)
}
