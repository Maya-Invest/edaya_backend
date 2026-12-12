use super::{Error, Result, Value, body, json, render};
use edaya_domain::messaging::{Action, Preferences};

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
