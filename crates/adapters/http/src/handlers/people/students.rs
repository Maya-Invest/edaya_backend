use crate::SchoolStore;
use crate::request::body;
use crate::response::render;
use crate::shared::entities;
use edaya_school::domain::access::authorization::Actor;
use edaya_school::domain::{Instant, Result, StudentId};
use edaya_school::services::people::{self, Edit};
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StudentStatus {
    student_id: StudentId,
    status: String,
}

pub(crate) fn register(
    repo: &impl SchoolStore,
    actor: &Actor,
    input: Value,
    now: Instant,
) -> Result<Value> {
    // The mobile client explicitly opts out of invitations. Keep
    // rejecting requests for an unsupported invitation side effect.
    let mut input = input;
    if let Some(fields) = input.as_object_mut()
        && fields.get("sendAccountInvitation") == Some(&Value::Bool(false))
    {
        fields.remove("sendAccountInvitation");
    }
    entities::dated(&mut input, &["birthDate", "enrollmentDate", "createdAt"])?;
    render(people::register_student(repo, actor, body(input)?, now)?)
}

pub(crate) fn edit(repo: &impl SchoolStore, actor: &Actor, input: Value) -> Result<Value> {
    render(people::edit_student(
        repo,
        actor,
        Edit::Profile(body(input)?),
    )?)
}

pub(crate) fn status(repo: &impl SchoolStore, actor: &Actor, input: Value) -> Result<Value> {
    let input: StudentStatus = body(input)?;
    render(people::edit_student(
        repo,
        actor,
        Edit::Status(input.student_id, input.status),
    )?)
}
