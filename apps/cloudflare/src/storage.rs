//! A single boundary for every read, write and delete in the shared staging bucket.
//! The account migration namespace is deliberately unreachable via attachment keys.
pub fn key(logical: &str) -> edaya_school::domain::Result<String> {
    let mut parts = logical.split('/');
    let tenant = parts.next().unwrap_or_default();
    let category = parts.next().unwrap_or_default();
    let group = match (tenant, category) {
        ("schools", _) if parts.clone().next() == Some("imports") => "imports",
        (_, "generated") => "documents",
        (_, "uploads") => "uploads",
        (_, "accepted") => "schools",
        _ => return Err(edaya_school::domain::Error::Storage),
    };
    // The existing staging bucket also holds v1 uploads and reports. Keep
    // every v2 operation, including cleanup and demo reset, in its own prefix.
    let prefix = if cfg!(feature = "staging-seed") {
        "rust/v2"
    } else {
        "rust"
    };
    let key = format!("{prefix}/{group}/{logical}");
    if key.len() > 1024
        || logical.contains('\\')
        || logical.chars().any(char::is_control)
        || logical.split('/').any(|p| matches!(p, "" | "." | ".."))
    {
        return Err(edaya_school::domain::Error::Storage);
    }
    Ok(key)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_bucket_isolation() {
        for (input, group) in [
            ("a/uploads/1", "uploads"),
            ("a/generated/2", "documents"),
            ("a/accepted/3", "schools"),
            ("schools/a/imports/b/id", "imports"),
        ] {
            let prefix = if cfg!(feature = "staging-seed") {
                "rust/v2"
            } else {
                "rust"
            };
            assert_eq!(key(input).unwrap(), format!("{prefix}/{group}/{input}"));
        }
        for bad in [
            "rust/migration/account",
            "/uploads/file",
            "a/accepted/../../old",
            "old/other",
            "id/uploads///foo",
            "a/accepted/..\\legacy",
        ] {
            assert!(key(bad).is_err())
        }
    }
}
