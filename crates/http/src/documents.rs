use super::*;
use edaya_application::{
    Session,
    documents::{self as app, Documents},
};
use edaya_domain::documents::{Issue, Selection as Papers};
use ring::digest::{SHA256, digest};

pub(super) fn accepts(method: &str, path: &str) -> bool {
    method == "GET" && path == "/core/guardian/child/papers"
        || method == "POST"
            && matches!(
                path,
                "/core/queries/list-document-templates"
                    | "/core/queries/list-document-issuances"
                    | "/core/queries/get-document-issuance"
                    | "/core/commands/request-document-issuance"
                    | "/core/commands/request-document-issuance-batch"
                    | "/core/commands/retry-document-issuance"
                    | "/core/commands/correct-document-issuance"
                    | "/core/commands/void-document-issuance"
            )
}
pub(super) fn handle(
    repo: &impl Documents,
    s: &Session,
    path: &str,
    input: Value,
    now: Instant,
) -> Result<Value> {
    match path {
        "/core/queries/list-document-templates" => render(app::catalog(repo, s)?),
        "/core/queries/list-document-issuances" => render(app::list(repo, s, body(input)?)?),
        "/core/queries/get-document-issuance" => render(app::get(
            repo,
            s,
            input["id"]
                .as_str()
                .ok_or(Error::Invalid("Missing document id"))?,
        )?),
        "/core/commands/request-document-issuance" | "/core/commands/correct-document-issuance" => {
            render(app::issue(
                repo,
                s,
                body(input)?,
                path.contains("correct-"),
                now,
            )?)
        }
        "/core/commands/void-document-issuance" | "/core/commands/retry-document-issuance" => {
            render(app::manage(
                repo,
                s,
                body(input)?,
                path.contains("retry-"),
                now,
            )?)
        }
        "/core/commands/request-document-issuance-batch" => {
            let invalid = Error::Invalid("Invalid document batch");
            let items = input["items"]
                .as_array()
                .filter(|v| (1..=50).contains(&v.len()))
                .ok_or(invalid.clone())?;
            if input["requestId"]
                .as_str()
                .is_none_or(|id| id.trim().is_empty())
            {
                return Err(invalid);
            }
            let mut commands = vec![];
            for item in items {
                let mut entry = item.clone();
                let map = entry.as_object_mut().ok_or(invalid.clone())?;
                map.remove("id");
                map.remove("issuanceId");
                for k in ["templateKey", "academicYearId", "locale"] {
                    map.insert(k.into(), input[k].clone());
                }
                commands.push(body::<Issue>(entry)?);
            }
            let mut rows = vec![];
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
        "/core/guardian/child/papers" => {
            let q: Papers = body(input)?;
            let fingerprint =
                sha(
                    &serde_json::to_vec(&(s.actor.profile(), &q.student_id, &q.academic_year_id))
                        .map_err(|_| Error::Storage)?,
                );
            let after = if let Some(token) = &q.cursor {
                let bad = Error::Invalid("Invalid family paper cursor");
                if token.len() > 4096 {
                    return Err(bad);
                }
                let (key, id): (String, String) =
                    serde_json::from_str(token).map_err(|_| bad.clone())?;
                if key != fingerprint || id.is_empty() {
                    return Err(bad);
                }
                id
            } else {
                String::new()
            };
            let rows = app::papers(repo, s, &q, &after)?;
            let cursor = (rows.len() > 30).then(|| json!([fingerprint, rows[29].id]).to_string());
            let items=rows.into_iter().take(30).map(|r|json!({"id":r.id,"templateKey":r.template_key,"sourceId":r.source_id,"number":r.number,"status":"ready"})).collect::<Vec<_>>();
            Ok(
                json!({"studentId":q.student_id,"academicYearId":q.academic_year_id,"items":items,"nextCursor":cursor}),
            )
        }
        _ => Err(Error::Missing),
    }
}
pub(super) fn sha(data: &[u8]) -> String {
    digest(&SHA256, data)
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
