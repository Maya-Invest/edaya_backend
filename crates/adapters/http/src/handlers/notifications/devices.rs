use crate::request::body;
use edaya_school::{
    domain::{Instant, Result, access::authorization::Actor, notifications::messaging::Register},
    ports::notifications::Devices,
    services::notifications::messaging::device,
};
use serde_json::{Value, json};

pub(crate) fn register(
    repo: &impl Devices,
    actor: &Actor,
    input: Value,
    now: Instant,
) -> Result<Value> {
    let registration: Register = body(input)?;
    device(
        repo,
        actor,
        registration.device,
        Some(registration.token),
        now,
    )?;
    Ok(json!({"message":"register-push-device completed"}))
}

pub(crate) fn unregister(
    repo: &impl Devices,
    actor: &Actor,
    input: Value,
    now: Instant,
) -> Result<Value> {
    device(repo, actor, body(input)?, None, now)?;
    Ok(json!({"message":"unregister-push-device completed"}))
}
