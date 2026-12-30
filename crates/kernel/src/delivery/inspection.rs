//! Read a bounded page of deliveries from a pre-authorized store.
use super::*;
use crate::{Error, Result};

pub trait DeliveryLookup {
    fn delivery(&self, id: &str) -> Result<Option<Delivery>>;
}

pub trait InspectionStore: DeliveryLookup {
    fn scan(&self, q: &Filter, offset: u32, limit: u32) -> Result<Vec<Delivery>>;
}

pub enum Audit<'a> {
    Page(&'a Filter),
    Detail(&'a Summary),
}

pub fn list(repo: &impl InspectionStore, q: &Filter) -> Result<Page> {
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

pub fn detail(repo: &impl DeliveryLookup, q: &Lookup) -> Result<Delivery> {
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
