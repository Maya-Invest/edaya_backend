use crate::people::Registry;
use edaya_authorization::Actor;
use edaya_domain::{delivery::*, *};

pub trait InspectionStore {
    fn delivery(&self, id: &str) -> Result<Option<Delivery>>;
    fn scan(&self, q: &Filter, offset: u32, limit: u32) -> Result<Vec<Delivery>>;
}
pub enum Audit<'a> {
    Page(&'a Filter),
    Detail(&'a Summary),
}
pub struct InboxPage {
    pub items: Vec<Preview>,
    pub unread_count: u64,
    pub more: bool,
}
pub trait Deliveries: InspectionStore + Registry {
    fn messages(&self, school: &SchoolId, personal: Option<&Profile>) -> Result<Vec<Message>>;
    fn inbox(
        &self,
        p: &Profile,
        limit: u32,
        cursor: Option<(Instant, String)>,
    ) -> Result<InboxPage>;
    fn update_delivery(&self, message: &Message) -> Result<()>;
}
pub(crate) fn list(repo: &impl InspectionStore, q: &Filter) -> Result<Page> {
    let limit = q.limit.unwrap_or(50);
    if !(1..=200).contains(&limit)
        || [&q.announcement_id, &q.event_key, &q.source_key]
            .into_iter()
            .flatten()
            .any(String::is_empty)
    {
        return Err(Error::Invalid("Invalid notification filters"));
    }
    let mut offset = q.offset.unwrap_or_default();
    let mut items = vec![];
    let filter = q.channel.is_some() || q.outcome.is_some();
    let stop = offset.saturating_add(2000);
    let mut exhausted = false;
    while items.len() < limit as usize && offset < stop {
        let size = if filter {
            200
        } else {
            limit - items.len() as u32
        };
        let rows = repo.scan(q, offset, size)?;
        let count = rows.len() as u32;
        let previous = offset;
        for row in rows {
            offset = offset.saturating_add(1);
            let outcomes = row.outcomes();
            if !filter
                || outcomes.iter().any(|c| {
                    q.channel.is_none_or(|v| v == c.channel)
                        && q.outcome.is_none_or(|v| v == c.confirmation)
                })
            {
                let mut delivery = row.message.summary;
                if q.school_id
                    .as_ref()
                    .is_some_and(|s| delivery.school_id != *s)
                {
                    return Err(Error::Forbidden);
                }
                if delivery.event_key.is_none() && delivery.announcement_id.is_some() {
                    delivery.event_key = Some("announcement.published".into())
                }
                items.push(Row {
                    delivery,
                    full: row.trail.is_some(),
                    outcomes,
                });
                if items.len() == limit as usize {
                    break;
                }
            }
        }
        if count < size {
            exhausted = offset - previous == count;
            break;
        }
    }
    Ok(Page {
        items,
        next_offset: (!exhausted).then_some(offset),
    })
}
pub(crate) fn detail(repo: &impl InspectionStore, q: &Lookup) -> Result<Delivery> {
    if q.delivery_id.is_empty() {
        return Err(Error::Invalid("Invalid delivery ID"));
    }
    repo.delivery(&q.delivery_id)?
        .filter(|d| {
            q.school_id
                .as_ref()
                .is_none_or(|s| *s == d.message.summary.school_id)
        })
        .ok_or(Error::Forbidden)
}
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
    if !row.belongs_to(actor.profile())
        || actor.profile().kind == Kind::Staff
            && !actor.school_grant("PERSONAL_COMMUNICATIONS_READ")
    {
        return Err(Error::Forbidden);
    }
    if row.mark_read(q.read_at.unwrap_or(now)) {
        repo.update_delivery(&row)?
    }
    Ok(row)
}
