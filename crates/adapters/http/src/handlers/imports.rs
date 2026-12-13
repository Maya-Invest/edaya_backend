use crate::request::body;
use crate::response::render;
use base64::{Engine, engine::general_purpose::STANDARD};
use edaya_school::domain::imports::{ImportKind, Mode, Parsed, Table, Upload, violation};
use edaya_school::domain::{Error, Instant, Result, YearId};
use edaya_school::{
    ports::imports::Imports,
    services::{Session, imports as app},
};
use serde::Deserialize;
use serde_json::{Value, json};

pub const MAX_BASE64: usize = 5_242_880_usize.div_ceil(3) * 4;
pub fn decode_upload(v: &mut Value) -> Result<(Upload, Vec<u8>)> {
    let data = v
        .as_object_mut()
        .and_then(|m| m.remove("base64"))
        .ok_or(Error::Invalid("Missing base64"))?;
    let data = data
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= MAX_BASE64)
        .ok_or(Error::Invalid("Invalid upload"))?;
    let bytes = STANDARD
        .decode(data)
        .map_err(|_| violation("IMPORT_BASE64_INVALID"))?;
    if bytes.is_empty() || bytes.len() > 5_242_880 {
        return Err(violation("IMPORT_FILE_INVALID"));
    }
    check(v, &["batchId", "fileId", "type", "fileName"])?;
    let q: Upload = body(v.clone())?;
    if q.file_name.is_empty() || q.file_name.encode_utf16().count() > 200 {
        return Err(Error::Invalid("Invalid file name"));
    }
    Ok((q, bytes))
}

fn check(v: &Value, keys: &[&str]) -> Result<()> {
    if v.as_object()
        .is_none_or(|m| m.keys().any(|k| !keys.contains(&k.as_str())))
        || (keys.contains(&"batchId")
            && v["batchId"]
                .as_str()
                .is_none_or(|s| s.is_empty() || s.encode_utf16().count() > 100))
    {
        return Err(Error::Invalid("Invalid import request"));
    }
    Ok(())
}

fn download(q: &Value, table: Table, name: String) -> Result<Value> {
    let format = q
        .get("format")
        .map_or(Some("xlsx"), Value::as_str)
        .ok_or(Error::Invalid("Invalid format"))?;
    let ty = match format {
        "csv" => "text/csv",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        _ => return Err(Error::Invalid("Invalid format")),
    };
    Ok(
        json!({"fileName":format!("{name}.{format}"),"contentType":ty,"format":format,"headers":table.headers,"rows":table.rows}),
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ParsedFile {
    input: Upload,
    parsed: Parsed,
    sha256: String,
    revision_id: String,
}

pub(crate) fn handle(
    repo: &impl Imports,
    s: &Session,
    path: &str,
    q: Value,
    at: Instant,
) -> Result<Value> {
    let a = &s.actor;
    let id = q["batchId"].as_str().unwrap_or("");
    let required = |key: &str| {
        q[key]
            .as_str()
            .ok_or(Error::Invalid("Missing import field"))
    };
    let revision = || body::<u32>(q["revision"].clone());
    let kind = || body::<ImportKind>(q["type"].clone());
    let year = || body::<YearId>(q["academicYearId"].clone());
    match path.strip_prefix("/core/imports/").unwrap_or(path) {
        "internal-import-authorization" if path == "internal-import-authorization" => {
            let input: Upload = body(q)?;
            app::authorize(repo, a, &input)?;
            render(repo.import_id())
        }
        "internal-import-parsed" if path == "internal-import-parsed" => {
            let parsed: ParsedFile = body(q)?;
            render(app::submit(
                repo,
                a,
                parsed.input,
                parsed.parsed,
                parsed.sha256,
                parsed.revision_id,
                at,
            )?)
        }
        "history" => {
            check(&q, &["before", "limit"])?;
            let limit = q
                .get("limit")
                .map(|v| body::<u32>(v.clone()))
                .transpose()?
                .unwrap_or(25);
            if !(1..=100).contains(&limit) {
                return Err(Error::Invalid("Invalid limit"));
            }
            let before = q.get("before").map(|_| required("before")).transpose()?;
            Ok(json!({"batches":app::history(repo,a,before,limit)?}))
        }
        "create" => {
            check(
                &q,
                &[
                    "academicYearId",
                    "defaultOnExisting",
                    "enrollmentEffectiveDate",
                ],
            )?;
            let mode = q
                .get("defaultOnExisting")
                .map(|v| body::<Mode>(v.clone()))
                .transpose()?
                .unwrap_or_default();
            render(app::create(
                repo,
                a,
                year()?,
                mode,
                body(q["enrollmentEffectiveDate"].clone())?,
                at,
            )?)
        }
        "settings" => {
            check(
                &q,
                &["batchId", "defaultOnExisting", "enrollmentEffectiveDate"],
            )?;
            render(app::settings(
                repo,
                a,
                id,
                body(q["defaultOnExisting"].clone())?,
                q.get("enrollmentEffectiveDate")
                    .map(|v| body(v.clone()))
                    .transpose()?,
                at,
            )?)
        }
        "validate" | "retry" | "detail" | "status" | "cancel" => {
            check(&q, &["batchId"])?;
            if path.ends_with("/validate") || path.ends_with("/retry") {
                return render(app::validate(repo, a, id, path.ends_with("/retry"), at)?);
            }
            if path.ends_with("/cancel") {
                return render(app::cancel(repo, a, id, at)?);
            }
            let d = app::detail(repo, a, id)?;
            if path.ends_with("/status") {
                let (version, updated) = repo.import_progress(id)?;
                Ok(json!({"batch":d.batch,"counts":d.counts,"version":version,"updatedAt":updated}))
            } else {
                render(d)
            }
        }
        "confirm" => {
            check(&q, &["batchId", "revision", "previewDigest"])?;
            let digest = required("previewDigest")?;
            if digest.len() != 64
                || !digest
                    .bytes()
                    .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
                || revision()? == 0
            {
                return Err(Error::Invalid("Invalid preview"));
            }
            render(app::confirm(repo, s, id, revision()?, digest, at)?)
        }
        "candidates" => {
            check(&q, &["batchId", "rowId", "field"])?;
            app::candidates(repo, a, id, required("rowId")?, required("field")?)
        }
        "resolve" => {
            check(
                &q,
                &[
                    "batchId", "rowId", "field", "targetId", "revision", "decision",
                ],
            )?;
            let decision = q
                .get("decision")
                .map(|_| required("decision"))
                .transpose()?;
            if !matches!(decision, None | Some("create" | "update")) {
                return Err(Error::Invalid("Invalid decision"));
            }
            render(app::resolve(
                repo,
                a,
                id,
                app::Resolution {
                    row_id: required("rowId")?.into(),
                    field: required("field")?.into(),
                    revision: revision()?,
                    target: q
                        .get("targetId")
                        .map(|_| required("targetId").map(String::from))
                        .transpose()?,
                    decision: decision.map(String::from),
                },
                at,
            )?)
        }
        "template" => {
            check(&q, &["type", "format"])?;
            download(
                &q,
                app::template(a, kind()?)?,
                format!("{}-v2", required("type")?),
            )
        }
        "report" => {
            check(&q, &["batchId", "fileId", "format"])?;
            let file = required("fileId")?;
            download(
                &q,
                app::report(repo, a, id, file)?,
                format!("corrections-{file}"),
            )
        }
        "export" => {
            check(&q, &["type", "format", "after", "limit", "academicYearId"])?;
            let limit = q
                .get("limit")
                .map(|v| body::<usize>(v.clone()))
                .transpose()?
                .unwrap_or(100);
            if !(1..=500).contains(&limit) {
                return Err(Error::Invalid("Invalid limit"));
            }
            let (table, next) = app::export(
                repo,
                a,
                kind()?,
                year()?,
                q.get("after").map(|_| required("after")).transpose()?,
                limit,
                at,
            )?;
            let mut result = download(&q, table, format!("{}-v2", required("type")?))?;
            result["nextCursor"] = json!(next);
            Ok(result)
        }
        _ => Err(Error::Missing),
    }
}
