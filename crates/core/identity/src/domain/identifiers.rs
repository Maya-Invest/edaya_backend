use super::{Result, STORAGE, bad};
use serde_json::Value;

pub(crate) fn identifiers(a: &Value) -> Result<&Vec<Value>> {
    a["identifiers"].as_array().ok_or(STORAGE)
}
pub(crate) fn typed(v: &Value, kind: &str) -> Option<String> {
    let ids = v["identifiers"].as_array()?;
    ids.iter()
        .filter(|id| id["kind"] == kind)
        .max_by_key(|id| id["messagingPrimary"] == true)?
        .get("value")?
        .as_str()
        .map(str::to_owned)
}

pub(crate) fn normalize(kind: &str, value: &str) -> Result<String> {
    let v = value.trim().to_lowercase();
    if v.len() > 254 || v.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(bad("invalid_identifier"));
    }
    match kind {
        "email"
            if v.split_once('@').is_some_and(|(l, r)| {
                !l.is_empty()
                    && r.contains('.')
                    && !r.contains('@')
                    && !r.starts_with('.')
                    && !r.ends_with('.')
            }) =>
        {
            Ok(v)
        }
        "phone"
            if v.len() == 14
                && PHONE_PREFIXES.iter().any(|p| v.starts_with(p))
                && v[1..].bytes().all(|b| b.is_ascii_digit()) =>
        {
            Ok(v)
        }
        "phone" if !v.starts_with("+225") => Err(bad("phone_country_unsupported")),
        _ => Err(bad("invalid_identifier")),
    }
}

pub const PHONE_PREFIXES: [&str; 3] = ["+22501", "+22505", "+22507"];
