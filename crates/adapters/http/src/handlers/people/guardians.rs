use crate::SchoolStore;
use crate::request::body;
use crate::response::render;
use edaya_school::domain::access::authorization::Actor;
use edaya_school::domain::{ActorId, Instant, Result, StudentId};
use edaya_school::services::onboarding::link::Issuer;
use edaya_school::services::people;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct GuardianQuery {
    pub(crate) guardian_id: ActorId,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Ended {
    guardian_id: ActorId,
    student_id: StudentId,
    #[serde(rename = "ended")]
    _ended: bool,
}

pub(crate) fn register(
    repo: &impl SchoolStore,
    actor: &Actor,
    input: Value,
    issuer: &Issuer<'_>,
    now: Instant,
) -> Result<Value> {
    render(people::register_guardian(
        repo,
        actor,
        body(input)?,
        issuer,
        now,
    )?)
}

pub(crate) fn remove(repo: &impl SchoolStore, actor: &Actor, input: Value) -> Result<Value> {
    let input: GuardianQuery = body(input)?;
    people::remove_guardian(repo, actor, &input.guardian_id)?;
    Ok(json!({"message":"remove-guardian completed"}))
}

pub(crate) fn update(repo: &impl SchoolStore, actor: &Actor, input: Value) -> Result<Value> {
    render(edaya_school::services::people::family::update(
        repo,
        actor,
        body(input)?,
    )?)
}

pub(crate) fn link(
    repo: &impl SchoolStore,
    actor: &Actor,
    path: &str,
    input: Value,
    now: Instant,
) -> Result<Value> {
    let create = path.ends_with("/link-guardian-to-student");
    if !create && input["ended"] == true {
        let input: Ended = body(input)?;
        return render(people::family::unlink(
            repo,
            actor,
            &input.guardian_id,
            &input.student_id,
        )?);
    }
    render(people::family::link(
        repo,
        actor,
        body(input)?,
        create,
        now,
    )?)
}
