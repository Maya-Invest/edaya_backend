use crate::SchoolStore;
use crate::handlers::people::family;
use crate::request::body;
use crate::response::render;
use edaya_school::domain::access::authorization::Actor;
use edaya_school::domain::{Instant, Result};
use edaya_school::services::read_models::home;
use serde_json::{Value, json};

pub(crate) fn choices(repo: &impl SchoolStore, actor: &Actor) -> Result<Value> {
    let profile = actor.profile();
    Ok(family::choices(
        edaya_school::services::people::family::choices(repo, actor)?,
        &profile.actor_id,
    ))
}

pub(crate) fn highlights(
    repo: &impl SchoolStore,
    actor: &Actor,
    input: Value,
    now: Instant,
) -> Result<Value> {
    render(home::highlights(repo, actor, body(input)?, now)?.0)
}

pub(crate) fn guardian(
    repo: &impl SchoolStore,
    actor: &Actor,
    input: Value,
    now: Instant,
) -> Result<Value> {
    let (highlights, events) = home::today(repo, actor, body(input)?, now)?;
    Ok(json!({"highlights":highlights,"events":events}))
}
