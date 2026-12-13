use crate::request::body;
use edaya_school::{
    domain::{Error, Instant, Result, documents::Issue},
    ports::documents::Documents,
    services::{Session, documents as app},
};
use serde_json::{Value, json};

pub(super) fn batch(
    repo: &impl Documents,
    s: &Session,
    mut input: Value,
    now: Instant,
) -> Result<Value> {
    let invalid = Error::Invalid("Invalid document batch");
    let Some(Value::Array(items)) = input.as_object_mut().and_then(|v| v.remove("items")) else {
        return Err(invalid);
    };
    if !(1..=50).contains(&items.len()) {
        return Err(invalid);
    }
    if input["requestId"]
        .as_str()
        .is_none_or(|id| id.trim().is_empty())
    {
        return Err(invalid);
    }
    // Validate the entire batch before issuing the first document.
    let mut commands = Vec::with_capacity(items.len());
    for mut entry in items {
        let map = entry.as_object_mut().ok_or(invalid.clone())?;
        map.remove("id");
        map.remove("issuanceId");
        for k in ["templateKey", "academicYearId", "locale"] {
            map.insert(k.into(), input[k].clone());
        }
        commands.push(body::<Issue>(entry)?);
    }
    let mut rows = Vec::with_capacity(commands.len());
    for q in commands {
        let mut row = json!({"sourceId":q.source_id,"requestId":q.request_id});
        match app::issue(repo, s, q, false, now) {
            Ok(doc) => {
                row["status"] = json!("requested");
                row["issuanceId"] = json!(doc.id)
            }
            Err(Error::Storage) => return Err(Error::Storage),
            Err(e) => {
                row["status"] = json!("denied");
                row["failureCode"] = json!(if let Error::Conflict(code, _) = e {
                    code
                } else {
                    "DOCUMENT_SOURCE_INACCESSIBLE"
                })
            }
        }
        rows.push(row)
    }
    Ok(json!({"items":rows}))
}
