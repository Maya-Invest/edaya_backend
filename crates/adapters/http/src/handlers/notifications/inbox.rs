//! The public cursor is a JSON string containing the last timestamp and delivery ID.
use crate::{request::body, response::render};
use edaya_school::{
    domain::{Error, Instant, Result, access::authorization::Actor},
    ports::notifications::Deliveries,
    services::notifications::delivery,
};
use serde_json::{Value, json};

fn cursor(value: &Value) -> Result<(Instant, String)> {
    const INVALID: Error = Error::Invalid("Invalid inbox cursor");
    let raw = value.as_str().ok_or(INVALID)?;
    let (at, id): (String, String) = serde_json::from_str(raw).map_err(|_| INVALID)?;
    if !at.ends_with('Z') || id.is_empty() {
        return Err(INVALID);
    }
    Ok((at.parse().map_err(|_| INVALID)?, id))
}

pub(crate) fn list(repo: &impl Deliveries, actor: &Actor, input: Value) -> Result<Value> {
    let limit = input
        .get("limit")
        .map(|v| {
            v.as_str()
                .and_then(|s| s.parse().ok())
                .ok_or(Error::Invalid("Invalid inbox query"))
        })
        .transpose()?
        .unwrap_or(30);
    let after = input.get("cursor").map(cursor).transpose()?;
    let page = delivery::inbox(repo, actor, limit, after)?;
    let next = page
        .items
        .last()
        .filter(|_| page.more)
        .map(|item| json!([item.at, item.id]).to_string());
    Ok(json!({
        "items": page.items,
        "nextCursor": next,
        "unreadCount": page.unread_count,
    }))
}

pub(crate) fn mark_read(
    repo: &impl Deliveries,
    actor: &Actor,
    input: Value,
    now: Instant,
) -> Result<Value> {
    render(delivery::read(repo, actor, body(input)?, now)?)
}
