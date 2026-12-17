use super::*;
use crate::request::body;
use base64::{Engine, engine::general_purpose::STANDARD};
use edaya_school::domain::imports::{Parsed, Upload, violation};
use serde::Deserialize;

const FILE_BYTES: usize = 5 * 1024 * 1024;
pub const MAX_BASE64: usize = FILE_BYTES.div_ceil(3) * 4;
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
    if bytes.is_empty() || bytes.len() > FILE_BYTES {
        return Err(violation("IMPORT_FILE_INVALID"));
    }
    Fields(v).batch(&["fileId", "type", "fileName"])?;
    let q = Upload::deserialize(&*v).map_err(|_| Error::Invalid("Invalid request body"))?;
    if q.file_name.is_empty() || q.file_name.encode_utf16().count() > 200 {
        return Err(Error::Invalid("Invalid file name"));
    }
    Ok((q, bytes))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ParsedFile {
    input: Upload,
    parsed: Parsed,
    sha256: String,
    revision_id: String,
}

pub(super) fn authorize(
    repo: &impl Imports,
    a: &Actor,
    input: Value,
    at: Instant,
) -> Result<Value> {
    let input: Upload = body(input)?;
    render(app::authorize_upload(repo, a, &input, at)?)
}

pub(super) fn submit(repo: &impl Imports, a: &Actor, input: Value, at: Instant) -> Result<Value> {
    let file: ParsedFile = body(input)?;
    render(app::commit_upload(
        repo,
        a,
        file.input,
        file.parsed,
        file.sha256,
        file.revision_id,
        at,
    )?)
}
