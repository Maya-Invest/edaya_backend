//! Shared direct-save transport. The caller chooses the public operations
//! for each resource. Every row goes through the application inside one transaction.
use crate::request::body;
pub(crate) use edaya_application::entities::{check_school, named};
use edaya_application::entities::{delete_all, save_all};
use edaya_school::domain::{Error, Instant, Result};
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
            let ids = save_all(rows, |row| {
                save(row)?["id"]
                    .as_str()
                    .map(str::to_owned)
                    .ok_or(Error::Storage)
            })?;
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
            delete_all(&ids, remove)?;
            Ok(json!({"message":format!("{name} batch deleted")}))
        }
        _ => Err(Error::Missing),
    }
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
