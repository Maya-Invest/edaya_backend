use edaya_school::domain::Error;
use serde_json::{Value, json};

pub(crate) fn response(error: Error) -> (u16, Value) {
    match error {
        Error::Unauthorized => (401, json!({"message":"Unauthorized"})),
        Error::Suspended => (
            403,
            json!({"code":"SCHOOL_SUSPENDED","message":"School access is suspended"}),
        ),
        Error::Forbidden => (
            403,
            json!({"message":"Operation is not permitted","code":"forbidden"}),
        ),
        Error::Invalid(message) => (400, json!({"message":message})),
        Error::Missing => (404, json!({"message":"Not found"})),
        Error::DroppedSubjects(items) => (
            409,
            json!({"code":"TRANSFER_OPTIONAL_CHOICES_ACKNOWLEDGMENT_REQUIRED","message":"Confirm the optional subjects unavailable in the destination class","details":{"unsupportedChoices":items}}),
        ),
        Error::Conflict("PUBLIC_SCHOOL_REGISTRATION_DISABLED", message) => {
            (503, json!({"message":message}))
        }
        Error::Conflict(code, message) => (409, json!({"code":code,"message":message})),
        Error::Storage => (500, json!({"message":"Internal server error occurred"})),
    }
}
