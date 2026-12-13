use super::*;

pub(super) type Moment = Instant;
pub type Answers = BTreeMap<String, Answer>;
pub type Counts = BTreeMap<u8, usize>;
pub const INVALID: &str = "FAMILY_FEEDBACK_LIFECYCLE_INVALID";
pub const INELIGIBLE: &str = "FAMILY_FEEDBACK_ELIGIBILITY_DENIED";
pub const ANSWER: &str = "FAMILY_FEEDBACK_ANSWER_INVALID";
pub const DISABLED: &str = "FAMILY_FEEDBACK_COMMENTS_DISABLED";
pub const TEMPLATE: &str = "FAMILY_FEEDBACK_TEMPLATE_INVALID";
pub const CLASS: &str = "FAMILY_FEEDBACK_CLASSES_REQUIRED";
pub const MISSING: &str = "FAMILY_FEEDBACK_NOT_FOUND";
pub const NO_TARGETS: &str = "FAMILY_FEEDBACK_NO_TARGETS";
pub const NO_SLOTS: &str = "FAMILY_FEEDBACK_NO_ELIGIBLE_SLOTS";
pub const CLOSED: &str = "FAMILY_FEEDBACK_CLOSED";
pub const PURGED: &str = "FAMILY_FEEDBACK_PURGED";
pub fn fail(code: &'static str, message: &str) -> Error {
    Error::Conflict(code, message.into())
}
pub(super) fn nullable<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Option<T>>, D::Error> {
    Option::deserialize(d).map(Some)
}
pub fn clean(s: &str, max: usize) -> Result<String> {
    let v = s.trim();
    if v.is_empty() || v.encode_utf16().count() > max {
        return Err(Error::Invalid("Invalid feedback text"));
    }
    Ok(v.into())
}
