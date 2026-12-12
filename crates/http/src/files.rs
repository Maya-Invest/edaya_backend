use super::*;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use edaya_application::{
    Session,
    documents::{self as docs, Documents},
    files as app,
};
use edaya_domain::files::{Attachment, Category, Child, Completion, Intent, conflict};
use ring::{
    aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey},
    digest::{SHA256, digest},
    rand::{SecureRandom, SystemRandom},
};

#[derive(Serialize, Deserialize)]
pub enum Effect {
    Upload(Intent),
    Download(Attachment),
    Portraits(Vec<Attachment>),
    Papers(Vec<Attachment>, bool),
    Copy(Attachment),
    Bytes(Attachment),
    Done(Value),
}
fn upload(path: &str) -> Option<(bool, Category)> {
    let cmd = path.strip_prefix("/core/commands/")?;
    let (op, res) = cmd.split_once('-')?;
    let kind = match res {
        "teacher-signature-upload" => Category::Signature,
        "school-issuance-asset-upload" => Category::Asset,
        "profile-photo-upload" => Category::Photo,
        _ => return None,
    };
    match op {
        "create" => Some((true, kind)),
        "complete" => Some((false, kind)),
        _ => None,
    }
}
pub fn external(method: &str, path: &str) -> bool {
    matches!(
        path,
        "internal-file-copy" | "internal-file-transfer" | "internal-file-reserve"
    ) || method == "GET" && path.starts_with("/core/files/")
        || method == "POST"
            && (upload(path).is_some()
                || matches!(
                    path,
                    "/core/queries/get-student-portrait-grants"
                        | "/core/queries/grant-document-download"
                        | "/core/queries/grant-document-bundle-download"
                ))
}
pub(super) fn accepts(method: &str, path: &str) -> bool {
    external(method, path)
        || path.starts_with("/core/entities/attachments/")
        || path.starts_with("/core/entities/student-photo-submissions/")
        || method == "GET" && path == "/core/guardian/child/photo"
        || method == "POST"
            && matches!(
                path,
                "/core/commands/clear-teacher-signature"
                    | "/core/commands/clear-school-issuance-asset"
                    | "/core/commands/submit-student-photo"
                    | "/core/commands/withdraw-student-photo-submission"
                    | "/core/commands/review-student-photo"
                    | "/core/commands/publish-student-photo"
            )
}
fn string<'a>(data: &'a Value, key: &str) -> Result<&'a str> {
    data[key]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or(Error::Invalid("Missing file field"))
}
fn effect(
    repo: &impl Documents,
    s: &Session,
    method: &str,
    path: &str,
    input: Value,
    max: u32,
    now: Instant,
) -> Result<Effect> {
    if path == "/core/queries/grant-document-download" {
        return Ok(Effect::Papers(
            vec![docs::download(repo, s, string(&input, "id")?)?],
            false,
        ));
    }
    if path == "/core/queries/grant-document-bundle-download" {
        let ids: Vec<String> = body(input["issuanceIds"].clone())?;
        if !(1..=50).contains(&ids.len()) {
            return Err(Error::Invalid("Invalid document bundle"));
        }
        return Ok(Effect::Papers(
            ids.into_iter()
                .map(|id| docs::download(repo, s, &id))
                .collect::<Result<Vec<_>>>()?,
            true,
        ));
    }
    if path == "internal-file-reserve" {
        app::reserve_copy(
            repo,
            s,
            string(&input, "id")?,
            string(&input, "checksum")?,
            now,
        )?;
        return Ok(Effect::Done(Value::Null));
    }
    if path == "internal-file-transfer" {
        let id = string(&input, "id")?;
        let file = match method {
            "GET" => docs::file(repo, s, id)?,
            "PUT" => app::pending(repo, s, id, now)?,
            _ => return Err(Error::Forbidden),
        };
        if input["key"] != file.storage_key {
            return Err(Error::Forbidden);
        }
        return Ok(Effect::Bytes(file));
    }
    if let Some(files) = path.strip_prefix("/core/files/") {
        let (id, action) = files.split_once('/').ok_or(Error::Missing)?;
        let id = percent_decode_str(id)
            .decode_utf8()
            .map_err(|_| Error::Missing)?;
        let a = docs::file(repo, s, &id)?;
        return match action {
            "download-url" => Ok(Effect::Download(a)),
            "content" => Ok(Effect::Download(a)),
            _ => Err(Error::Missing),
        };
    }
    if path == "/core/queries/get-student-portrait-grants" {
        return Ok(Effect::Portraits(app::grants(repo, s, body(input)?)?));
    }
    let (path, input, verified) = if path == "internal-file-copy" {
        let (p, q, hash): (String, Value, String) = body(input)?;
        (p, q, Some(hash))
    } else {
        (path.to_owned(), input, None)
    };
    let (create, kind) = upload(&path).ok_or(Error::Missing)?;
    if create {
        if kind == Category::Signature
            && input.as_object().is_none_or(|m| {
                m.keys().any(|k| {
                    !matches!(
                        k.as_str(),
                        "fileName" | "mimeType" | "sizeBytes" | "attachmentId"
                    )
                })
            })
        {
            return Err(Error::Invalid("Invalid signature"));
        }
        return Ok(Effect::Upload(app::create(
            repo,
            s,
            body(input)?,
            kind,
            max,
            now,
        )?));
    }
    let value = if kind == Category::Signature {
        if input.as_object().is_none_or(|m| m.len() != 1) {
            return Err(Error::Invalid("Invalid signature"));
        }
        app::complete(
            repo,
            s,
            kind,
            string(&input, "attachmentId")?,
            None,
            verified.as_deref(),
            now,
        )?
    } else {
        let q: Completion = body(input)?;
        app::complete(repo, s, kind, &q.id, Some(&q), verified.as_deref(), now)?
    };
    match value {
        app::Finished::Copy(v) => Ok(Effect::Copy(v)),
        app::Finished::Ready(v) => Ok(Effect::Done(render(v)?)),
        app::Finished::Teacher(v) => Ok(Effect::Done(render(v)?)),
    }
}
pub(super) fn handle(
    repo: &impl Documents,
    s: &Session,
    method: &str,
    path: &str,
    input: Value,
    max: u32,
    now: Instant,
) -> Result<Value> {
    if external(method, path) {
        return render(effect(repo, s, method, path, input, max, now)?);
    }
    if let Some(action) = path.strip_prefix("/core/entities/attachments/") {
        let ids = if method == "GET" {
            vec![
                percent_decode_str(action)
                    .decode_utf8()
                    .map_err(|_| Error::Missing)?
                    .into_owned(),
            ]
        } else if let Some(id) = input["id"].as_str() {
            vec![id.to_owned()]
        } else if input["id"]["$in"].is_array() {
            body(input["id"]["$in"].clone())?
        } else {
            vec![]
        };
        return catalog::resource(
            catalog::rows(app::list(repo, s, &ids)?)?,
            method,
            action,
            input,
            &[
                "id",
                "schoolId",
                "ownerKind",
                "ownerId",
                "purpose",
                "fileName",
                "mimeType",
                "status",
                "createdAt",
                "uploadedById",
                "sizeBytes",
            ],
        );
    }
    if let Some(action) = path.strip_prefix("/core/entities/student-photo-submissions/") {
        let student = input["studentId"]
            .as_str()
            .map(StudentId::new)
            .transpose()?;
        return catalog::resource(
            catalog::rows(app::visible(repo, s, student.as_ref())?)?,
            method,
            action,
            input,
            &[
                "id",
                "schoolId",
                "studentId",
                "status",
                "submitterGuardianId",
                "attachmentId",
                "version",
                "createdAt",
                "updatedAt",
                "reviewedAt",
                "reviewerStaffId",
            ],
        );
    }
    match path {
        "/core/commands/clear-teacher-signature" => {
            render(app::clear_signature(repo, s, body(input)?, now)?)
        }
        "/core/commands/clear-school-issuance-asset" => {
            render(app::clear_asset(repo, s, string(&input, "purpose")?, now)?)
        }
        "/core/commands/submit-student-photo" => {
            render(app::submit(repo, s, body(input)?, max, now)?)
        }
        "/core/commands/withdraw-student-photo-submission"
        | "/core/commands/review-student-photo" => render(app::decide(
            repo,
            s,
            body(input)?,
            path.ends_with("review-student-photo"),
            max,
            now,
        )?),
        "/core/commands/publish-student-photo" => {
            render(app::publish(repo, s, body(input)?, max, now)?)
        }
        "/core/guardian/child/photo" => {
            let q: Child = body(input)?;
            let (v, state) = app::child(repo, s, &q)?;
            let decision = match state {
                app::State::None => json!({"status":"none"}),
                app::State::Pending(row) => {
                    json!({"status":"pending","ownSubmission":row.map(|r|json!({"id":r.id,"attachmentId":r.attachment_id,"version":r.version}))})
                }
                app::State::Rejected(reason) => json!({"status":"rejected","reason":reason}),
            };
            Ok(
                json!({"student":{"id":v.id,"schoolId":v.school_id,"firstName":v.first_name,"lastName":v.last_name,"status":v.status,"identifier":v.identifier,"photoUrl":v.photo_url},"academicYearId":q.academic_year_id,"decision":decision}),
            )
        }
        _ => Err(Error::Missing),
    }
}

pub const PREFIX: &str = "/core/files/memory/";
pub struct Links(LessSafeKey);
impl Links {
    pub fn new(secret: &str) -> Result<Self> {
        if secret.len() < 32 {
            return Err(Error::Storage);
        }
        let key = digest(&SHA256, format!("edaya/file/v1/{secret}").as_bytes());
        UnboundKey::new(&AES_256_GCM, key.as_ref())
            .map(|k| Self(LessSafeKey::new(k)))
            .map_err(|_| Error::Storage)
    }
    fn token(
        &self,
        req: &SchoolRequest,
        a: &Attachment,
        method: &str,
        expires: Instant,
    ) -> Result<String> {
        let mut nonce = [0; 12];
        SystemRandom::new()
            .fill(&mut nonce)
            .map_err(|_| Error::Storage)?;
        let mut data = serde_json::to_vec(&(
            expires.timestamp(),
            &req.school,
            &req.year,
            &req.kind,
            &req.actor,
            &req.principal,
            &a.id,
            &a.storage_key,
        ))
        .map_err(|_| Error::Storage)?;
        self.0
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(method.as_bytes()),
                &mut data,
            )
            .map_err(|_| Error::Storage)?;
        Ok(B64.encode([nonce.as_slice(), &data].concat()))
    }
    pub fn open(&self, method: &str, token: &str, now: Instant) -> Result<SchoolRequest> {
        if !(40..=16384).contains(&token.len()) || !matches!(method, "GET" | "PUT") {
            return Err(Error::Forbidden);
        }
        let mut data = B64.decode(token).map_err(|_| Error::Forbidden)?;
        let (nonce, data) = data.split_at_mut(12);
        let bytes = self
            .0
            .open_in_place(
                Nonce::try_assume_unique_for_key(nonce).map_err(|_| Error::Forbidden)?,
                Aad::from(method.as_bytes()),
                data,
            )
            .map_err(|_| Error::Forbidden)?;
        let (until, school, year, kind, actor, principal, id, key): (
            i64,
            _,
            _,
            _,
            _,
            _,
            String,
            String,
        ) = serde_json::from_slice(bytes).map_err(|_| Error::Forbidden)?;
        if until <= now.timestamp() {
            return Err(Error::Forbidden);
        }
        Ok(SchoolRequest {
            policy: None,
            method: method.into(),
            path: "internal-file-transfer".into(),
            principal,
            school,
            year,
            kind,
            actor,
            body: json!({"id":id,"key":key}),
        })
    }
    pub fn grant(
        &self,
        origin: &str,
        req: &SchoolRequest,
        v: Effect,
        now: Instant,
    ) -> Result<Value> {
        let url = |a: &Attachment, method: &str, expires| {
            self.token(req, a, method, expires)
                .map(|token| format!("{origin}{PREFIX}{token}"))
        };
        let expires = now + chrono::Duration::minutes(15);
        match v {
            Effect::Upload(u) => {
                let a = u.attachment;
                Ok(
                    json!({"attachmentId":a.id,"storageKey":a.storage_key,"uploadUrl":url(&a,"PUT",u.expires_at)?,"expiresAt":u.expires_at,"headers":{"Content-Type":a.mime_type},"status":"pending_upload"}),
                )
            }
            Effect::Download(a) => {
                Ok(json!({"downloadUrl":url(&a,"GET",expires)?,"expiresAt":expires}))
            }
            Effect::Papers(rows, bundle) => {
                let mut items = vec![];
                for a in rows {
                    items.push(json!({"downloadUrl":url(&a,"GET",expires)?,"expiresAt":expires,"issuanceId":a.owner_id,"fileName":a.file_name}))
                }
                if bundle {
                    Ok(json!({"items":items}))
                } else {
                    items.pop().ok_or(Error::Missing)
                }
            }
            Effect::Portraits(images) => {
                let mut grants = vec![];
                for a in images {
                    grants.push(json!({"studentId":a.owner_id,"attachmentId":a.id,"checksum":a.checksum,"downloadUrl":url(&a,"GET",expires)?,"expiresAt":expires}))
                }
                Ok(json!({"grants":grants}))
            }
            _ => Err(Error::Storage),
        }
    }
}
fn valid_signature(data: &[u8]) -> bool {
    if data.len() < 33 || data[12..16] != *b"IHDR" || data[24] != 8 || data[28] != 0 {
        return false;
    }
    for offset in [16, 20] {
        let n = u32::from_be_bytes(data[offset..offset + 4].try_into().unwrap());
        if !(1..=1024).contains(&n) {
            return false;
        }
    }
    let mut buf = &data[8..];
    while buf.len() >= 12 {
        let n = u32::from_be_bytes(buf[..4].try_into().unwrap()) as usize;
        if n > buf.len() - 12 || &buf[4..8] == b"acTL" {
            return false;
        }
        if &buf[4..8] == b"IEND" {
            if n != 0 || buf.len() != 12 {
                return false;
            }
            break;
        }
        buf = &buf[n + 12..]
    }
    let mut decoder =
        png::Decoder::new_with_limits(std::io::Cursor::new(data), png::Limits { bytes: 8_388_608 });
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    let Ok(mut reader) = decoder.read_info() else {
        return false;
    };
    let Some(size) = reader.output_buffer_size().filter(|v| *v <= 4_194_304) else {
        return false;
    };
    reader.next_frame(&mut vec![0; size]).is_ok() && reader.finish().is_ok()
}
pub fn validate(a: &Attachment, data: &[u8]) -> Result<String> {
    let valid = match a.mime_type.as_str() {
        "image/png" => {
            data.starts_with(b"\x89PNG\r\n\x1a\n")
                && (a.purpose != "teacher.signature" || valid_signature(data))
        }
        "image/jpeg" => data.starts_with(&[255, 216, 255]),
        "image/webp" => data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP"),
        _ => false,
    };
    if !valid {
        return Err(conflict(
            "ATTACHMENT_CONTENT_INVALID",
            "Uploaded content does not match the admitted type",
        ));
    }
    Ok(digest(&SHA256, data)
        .as_ref()
        .iter()
        .map(|n| format!("{n:02x}"))
        .collect())
}
pub fn data_uri(mime: &str, bytes: &[u8]) -> String {
    format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    )
}
pub fn document_checksum(bytes: &[u8]) -> String {
    super::documents::sha(bytes)
}
