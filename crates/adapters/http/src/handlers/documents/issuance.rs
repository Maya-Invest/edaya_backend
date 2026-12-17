use edaya_school::{
    domain::{Error, Instant, Result},
    ports::documents::Documents,
    services::{Session, documents as app},
};
use serde_json::{Value, json};

pub(super) fn batch(
    repo: &impl Documents,
    s: &Session,
    input: Value,
    now: Instant,
) -> Result<Value> {
    let invalid = Error::Invalid("Invalid document batch");
    let rows = input["items"].as_array().ok_or(invalid.clone())?;
    app::Batch::validate_header(input["requestId"].as_str().unwrap_or_default(), rows.len())?;
    if rows.iter().any(|row| !row.is_object()) {
        return Err(invalid);
    }
    let batch = crate::request::body(input)?;
    let items = app::issue_batch(repo, s, batch, now)?
        .into_iter()
        .map(|row| {
            let mut value = json!({"sourceId": row.source_id, "requestId": row.request_id});
            match row.outcome {
                Ok(id) => {
                    value["status"] = json!("requested");
                    value["issuanceId"] = json!(id);
                }
                Err(code) => {
                    value["status"] = json!("denied");
                    value["failureCode"] = json!(code);
                }
            }
            value
        })
        .collect::<Vec<_>>();
    Ok(json!({"items":items}))
}
