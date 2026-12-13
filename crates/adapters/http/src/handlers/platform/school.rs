//! School-facing platform operations. The school verifies the manager before
//! the platform receives a preferences or support request.
use crate::{request::body, response::render};
use edaya_platform::{
    domain::{Effective, Error, Instant, Principal, Result},
    ports::Administration,
    services::preferences as save_preferences,
};
use edaya_school::{
    domain::access::authorization::Actor, ports::access::Profiles,
    services::access::support::manager as verify_manager,
};
use serde_json::{Value, json};

pub(crate) fn capabilities(policy: &Effective, input: Value) -> Result<Value> {
    if input != json!({}) {
        return Err(Error::Invalid("Invalid capabilities request"));
    }
    render(policy)
}

pub(crate) fn manager(repo: &impl Profiles, actor: &Actor) -> Result<Value> {
    render(verify_manager(repo, actor)?)
}

pub(super) fn preferences(
    repo: &impl Administration,
    principal: &Principal,
    request: Value,
    now: Instant,
) -> Result<Value> {
    let (manager, path, input): (_, String, Value) = body(request)?;
    let change = match path.as_str() {
        "get" if input == json!({}) => None,
        "get" => return Err(Error::Invalid("Unexpected school preference fields")),
        "update"
            if input["preferences"]
                .get("notifications")
                .is_some_and(Value::is_null) =>
        {
            return Err(Error::Invalid("Expected notification channels"));
        }
        "update" => Some(body(input)?),
        _ => return Err(Error::Missing),
    };
    render(save_preferences(repo, principal, manager, change, now)?)
}

pub(super) fn support(
    repo: &impl Administration,
    principal: &Principal,
    request: Value,
    now: Instant,
) -> Result<Value> {
    let (manager, path, input): (_, String, _) = body(request)?;
    super::support::handle(repo, principal, Some(manager), &path, input, now)
}
