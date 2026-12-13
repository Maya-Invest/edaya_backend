use super::*;

pub fn invalid() -> Error {
    Error::Conflict(
        "PERMISSION_SCOPE_INVALID",
        "Invalid permission scopes".into(),
    )
}
pub fn unknown() -> Error {
    Error::Conflict(
        "UNKNOWN_PERMISSION_PROFILE",
        "Unknown permission profile".into(),
    )
}
pub fn grain(s: &Scope) -> Option<&str> {
    match s {
        Scope::ClassGroup { .. } => Some("class_group"),
        Scope::GradeLevel { .. } => Some("grade_level"),
        Scope::Subject { .. } => Some("subject"),
        Scope::Student { .. } => Some("student"),
        Scope::All { grain }
            if matches!(
                grain.as_str(),
                "class_group" | "grade_level" | "subject" | "student"
            ) =>
        {
            Some(grain)
        }
        _ => None,
    }
}
pub fn unique<T: Eq + std::hash::Hash>(list: &[T]) -> bool {
    let mut seen = HashSet::new();
    list.iter().all(|s| seen.insert(s))
}
pub fn selections(scopes: &[Scope]) -> Result<()> {
    if !unique(scopes) || scopes.iter().any(|s| grain(s).is_none()) {
        return Err(Error::Invalid("Expected unique resource selections"));
    }
    Ok(())
}
