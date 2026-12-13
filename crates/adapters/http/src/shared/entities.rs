//! Shared direct-save transport. The caller chooses the public operations
//! for each resource. Every row goes through the application inside one transaction.
use crate::request::body;
use edaya_school::domain::{Error, Instant, Result, SchoolId};
use serde_json::{Value, json};

pub(crate) fn mutation(
    name: &str,
    action: &str,
    input: Value,
    mut save: impl FnMut(Value) -> Result<Value>,
    mut remove: impl FnMut(&str) -> Result<()>,
) -> Result<Value> {
    let bad = Error::Invalid("Invalid entity mutation");
    match action {
        "save" => save(input),
        "batch-save" => {
            let rows: Vec<Value> = body(input["entities"].clone())?;
            if rows.len() > 100 {
                return Err(bad);
            }
            let mut ids = Vec::new();
            for row in rows {
                let saved = save(row)?;
                ids.push(saved["id"].as_str().ok_or(Error::Storage)?.to_owned());
            }
            Ok(json!({"ids":ids}))
        }
        "delete" => {
            let id = input["id"]
                .as_str()
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .ok_or(bad)?;
            remove(id)?;
            Ok(json!({"message":format!("{name} {id} deleted")}))
        }
        "batch-delete" => {
            let ids: Vec<String> = body(input["ids"].clone())?;
            if ids.len() > 100 || ids.iter().any(|v| v.trim().is_empty()) {
                return Err(bad);
            }
            for id in ids {
                remove(id.trim())?
            }
            Ok(json!({"message":format!("{name} batch deleted")}))
        }
        _ => Err(Error::Missing),
    }
}

/// Some generated clients include the school on commands already scoped
/// by the session. Never let the payload select a different tenant.
pub(crate) fn check_school(value: &mut Value, school: &SchoolId) -> Result<()> {
    if let Some(id) = value.as_object_mut().and_then(|o| o.remove("schoolId"))
        && id != school.as_str()
    {
        return Err(Error::Forbidden);
    }
    Ok(())
}

pub(crate) fn dated(value: &mut Value, fields: &[&str]) -> Result<()> {
    for field in fields {
        if let Some(entry) = value.get_mut(field) {
            if let Some(s) = entry.as_str().filter(|s| s.len() == 10) {
                let date = chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d")
                    .map_err(|_| Error::Invalid("Invalid date"))?;
                *entry = json!(format!("{date}T00:00:00.000Z"));
            } else if let Some(ms) = entry.as_i64() {
                *entry = json!(
                    Instant::from_timestamp_millis(ms).ok_or(Error::Invalid("Invalid date"))?
                );
            }
        }
    }
    Ok(())
}

pub(crate) fn named(value: &mut Value, command: bool, now: Instant) -> Result<()> {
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
