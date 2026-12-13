use super::*;

pub const MAX_AMOUNT: i64 = 9_007_199_254_740_991;
pub fn fail(code: &'static str, detail: impl Into<String>) -> Error {
    Error::Conflict(code, detail.into())
}
pub fn amount(v: i64) -> Result<i64> {
    if !(0..=MAX_AMOUNT).contains(&v) {
        return Err(Error::Invalid("Invalid monetary amount"));
    }
    Ok(v)
}
pub fn sum(values: impl IntoIterator<Item = i64>) -> Result<i64> {
    values
        .into_iter()
        .try_fold(0i64, |total, v| amount(total + amount(v)?))
}
pub fn clean(value: &str) -> Result<String> {
    let s = value.trim();
    if s.is_empty() || s.contains('\0') {
        return Err(Error::Invalid("Required finance text is missing"));
    }
    Ok(s.to_owned())
}
pub(super) fn nullable<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Option<T>>, D::Error> {
    Option::deserialize(d).map(Some)
}
