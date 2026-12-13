use crate::request::body;
use crate::response::render;
use edaya_school::domain::{Error, Result};
use edaya_school::{
    domain::{
        access::authorization::Actor,
        communications::DeliveryMethods,
        notifications::messaging::{Action, Preferences},
    },
    ports::communications::Communications,
    services::notifications::messaging::account,
};
use serde_json::{Value, json};

pub(crate) fn scope(
    repo: &impl Communications,
    actor: &Actor,
    methods: &DeliveryMethods,
) -> Result<Value> {
    let account = account(actor)?;
    render((account, methods.business_policy(&repo.templates()?)))
}

pub fn action(method: &str, path: &str, input: Value) -> Result<Action> {
    Ok(match (method, path) {
        ("GET", "/core/me/messaging") => Action::Read,
        ("POST", "/core/me/messaging/preferences") => {
            if input
                .as_object()
                .is_none_or(|o| o.values().any(Value::is_null))
            {
                return Err(Error::Invalid("Invalid preferences"));
            }
            Action::Update(body(input)?)
        }
        ("POST", "/core/me/messaging/verify") => Action::Start(body(input)?),
        ("POST", "/core/me/messaging/confirm") => Action::Confirm(body(input)?),
        _ => return Err(Error::Missing),
    })
}

pub fn settings(p: Preferences) -> Result<Value> {
    render(p)
}

pub fn challenge(id: &str) -> Result<Value> {
    Ok(json!({"challenge":id}))
}

pub fn rejected() -> Error {
    Error::Conflict(
        "invalid_code",
        "Verification code invalid or expired".into(),
    )
}
