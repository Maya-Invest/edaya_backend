use super::*;

pub(in crate::domain) use edaya_kernel::optional_instant;
pub(in crate::domain) fn identifier(value: Option<String>) -> Result<Option<String>> {
    let Some(value) = value else { return Ok(None) };
    let normalized = value.nfkc().collect::<String>().trim().to_ascii_uppercase();
    if normalized.is_empty() {
        return Ok(None);
    }
    if normalized.len() > 20
        || normalized
            .split('-')
            .any(|s| s.is_empty() || !s.bytes().all(|b| b.is_ascii_alphanumeric()))
    {
        return Err(Error::Invalid("Invalid identifier"));
    }
    Ok(Some(normalized))
}

pub(in crate::domain) fn preserve_identifier(
    old: &Option<String>,
    next: Option<String>,
) -> Result<()> {
    if *old != identifier(next)? {
        return Err(Error::Conflict(
            "IDENTIFIER_CORRECTION_REQUIRED",
            "Use the identifier correction command".into(),
        ));
    }
    Ok(())
}
