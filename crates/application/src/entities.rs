//! Shared entity edits. The driver provides the transaction and normalizes date encodings.
use edaya_school::{
    domain::{
        Error, Instant, Result, SchoolId,
        academics::academic::{Resource, Save},
        access::authorization::Actor,
    },
    ports::academics::CalendarWrites,
    services::academics::academic,
};
use serde_json::{Value, json};

pub fn save_all<T, U>(rows: Vec<T>, save: impl FnMut(T) -> Result<U>) -> Result<Vec<U>> {
    if rows.len() > 100 {
        return Err(Error::Invalid("Invalid entity mutation"));
    }
    rows.into_iter().map(save).collect()
}
pub fn delete_all(ids: &[String], mut remove: impl FnMut(&str) -> Result<()>) -> Result<()> {
    if ids.len() > 100 || ids.iter().any(|id| id.trim().is_empty()) {
        return Err(Error::Invalid("Invalid entity mutation"));
    }
    for id in ids {
        remove(id.trim())?;
    }
    Ok(())
}

/// Some generated clients include the school on commands already scoped
/// by the session. Never let the payload select a different tenant.
pub fn check_school(value: &mut Value, school: &SchoolId) -> Result<()> {
    if let Some(id) = value.as_object_mut().and_then(|o| o.remove("schoolId"))
        && id != school.as_str()
    {
        return Err(Error::Forbidden);
    }
    Ok(())
}

pub fn named(value: &mut Value, command: bool, now: Instant) -> Result<()> {
    let fields = value
        .as_object_mut()
        .ok_or(Error::Invalid("Invalid entity"))?;
    let name = fields
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or(Error::Invalid("Invalid name"))?
        .to_owned();
    let short = fields
        .get("shortName")
        .map(|v| v.as_str().ok_or(Error::Invalid("Invalid short name")))
        .transpose()?;
    if command || short.is_some() {
        fields.insert(
            "shortName".into(),
            json!(edaya_school::domain::academics::academic::short_name(
                &name, short
            )?),
        );
    }
    fields.insert("name".into(), json!(name));
    fields.entry("createdAt").or_insert(json!(now));
    Ok(())
}

/// Apply the same tenant, lifecycle and short-name rules to calendar entries from any driver.
pub fn save_calendar(
    repo: &impl CalendarWrites,
    actor: &Actor,
    resource: Resource,
    command: bool,
    mut entry: Value,
    now: Instant,
) -> Result<Save> {
    let fields = entry
        .as_object_mut()
        .ok_or(Error::Invalid("Missing entity"))?;
    match resource {
        Resource::Year => {
            if command {
                fields.insert("status".into(), json!("draft"));
                fields.insert("createdAt".into(), json!(now));
            } else {
                fields.entry("status").or_insert(json!("draft"));
            }
        }
        Resource::Definition => {
            fields.entry("isTeachingSlot").or_insert(json!(true));
            if command {
                fields.insert("schoolId".into(), json!(actor.profile().school_id));
                if !fields.contains_key("shortName")
                    && let Some(old) = repo
                        .definitions()?
                        .into_iter()
                        .find(|old| fields.get("id").and_then(Value::as_str) == Some(&old.id))
                    && let Some(name) = old.short_name
                {
                    fields.insert("shortName".into(), json!(name));
                }
            }
        }
        Resource::Period => {}
    }
    named(&mut entry, command, now)?;
    let invalid = |_| Error::Invalid("Invalid request body");
    let row = match resource {
        Resource::Year => Save::Year(serde_json::from_value(entry).map_err(invalid)?),
        Resource::Period => Save::Period(serde_json::from_value(entry).map_err(invalid)?),
        Resource::Definition => Save::Definition(serde_json::from_value(entry).map_err(invalid)?),
    };
    academic::save(repo, actor, &row)?;
    Ok(row)
}
