use crate::SchoolStore;
use crate::handlers::read_models::assignments::render_assignments;
use crate::request::body;
use crate::response::render;
use edaya_school::domain::access::authorization::Actor;
use edaya_school::domain::{ActorId, Error, Instant, Result};
use edaya_school::services::Session;
use edaya_school::services::academics::teaching;
use edaya_school::services::onboarding::link::Issuer;
use edaya_school::services::people;
use serde::Deserialize;
use serde_json::{Value, json};

pub(crate) fn register(
    repo: &impl SchoolStore,
    actor: &Actor,
    input: Value,
    issuer: &Issuer<'_>,
    now: Instant,
) -> Result<Value> {
    render(people::register_teacher(
        repo,
        actor,
        body(input)?,
        issuer,
        now,
    )?)
}

pub(crate) fn edit(repo: &impl SchoolStore, actor: &Actor, input: Value) -> Result<Value> {
    render(teaching::edit(repo, actor, body(input)?)?)
}

pub(crate) fn edit_self(repo: &impl SchoolStore, session: &Session, input: Value) -> Result<Value> {
    render(teaching::edit_self(repo, session, body(input)?)?)
}

pub(crate) fn assign(
    repo: &impl SchoolStore,
    actor: &Actor,
    input: Value,
    now: Instant,
) -> Result<Value> {
    let row = teaching::assign(repo, actor, body(input)?, now)?;
    render_assignments(repo, vec![row])?
        .pop()
        .ok_or(Error::Storage)
}

pub(crate) fn remove_assignment(
    repo: &impl SchoolStore,
    actor: &Actor,
    input: Value,
) -> Result<Value> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Remove {
        teacher_assignment_id: String,
    }
    let q: Remove = body(input)?;
    teaching::remove_assignment(repo, actor, &q.teacher_assignment_id)?;
    Ok(json!({"message":"remove-teacher-assignment completed"}))
}

pub(crate) fn status(repo: &impl SchoolStore, actor: &Actor, input: Value) -> Result<Value> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Change {
        teacher_id: ActorId,
        is_active: bool,
    }
    let q: Change = body(input)?;
    render(teaching::status(repo, actor, &q.teacher_id, q.is_active)?)
}

pub(crate) fn remove(repo: &impl SchoolStore, actor: &Actor, input: Value) -> Result<Value> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Remove {
        teacher_id: ActorId,
    }
    let q: Remove = body(input)?;
    teaching::remove(repo, actor, &q.teacher_id)?;
    Ok(json!({"message":"remove-teacher completed"}))
}
