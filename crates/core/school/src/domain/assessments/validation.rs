use super::*;

pub(super) fn nullable<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Option<T>>, D::Error> {
    Option::deserialize(d).map(Some)
}
pub(super) fn one() -> f64 {
    1.0
}
pub fn required(raw: &str) -> Result<String> {
    let value = raw.trim();
    if value.is_empty() {
        return Err(Error::Invalid("Required assessment field is empty"));
    }
    Ok(value.to_owned())
}
pub fn conflict(code: &'static str, description: &str) -> Error {
    Error::Conflict(code, description.into())
}
pub fn check_policy(expected: Option<u32>, policy: Option<&GradingPolicy>) -> Result<u32> {
    let revision = policy.map_or(0, |p| p.revision);
    if expected.is_some_and(|v| v != revision) {
        return Err(conflict(
            "GRADING_REVISION_CONFLICT",
            "Reload the grading configuration before entering marks",
        ));
    }
    Ok(revision)
}
