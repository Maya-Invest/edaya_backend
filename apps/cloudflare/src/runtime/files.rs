use super::*;
use domain::documents::files::{Attachment, conflict};
use edaya_http::files::{Effect, Links};
use worker::{Bucket, HttpMetadata};

pub(super) fn links(env: &Env) -> domain::Result<Links> {
    let secret = env
        .secret("EDAYA_FILE_SECRET")
        .map_err(|_| Error::Storage)?;
    Links::new(&secret.to_string())
}
async fn dispatch(env: &Env, req: &SchoolRequest) -> Result<Response> {
    let stub = env
        .durable_object("SCHOOLS")?
        .get_by_name(&Key::School(req.school.as_str().to_owned()).name())?;
    internal(stub, serde_json::to_string(req)?).await
}
fn size_error() -> Error {
    conflict(
        "ATTACHMENT_SIZE_MISMATCH",
        "Upload size must match the issued intent",
    )
}
fn mime_error() -> Error {
    conflict(
        "ATTACHMENT_MIME_TYPE_MISMATCH",
        "Upload content type must match the issued intent",
    )
}
pub(super) async fn delete(bucket: &Bucket, key: &str) -> Result<()> {
    let scoped = crate::storage::key(key)
        .map_err(|_| worker::Error::RustError("Invalid storage path".into()))?;
    bucket.delete(&scoped).await
}
pub(super) async fn store(
    bucket: &Bucket,
    key: &str,
    ty: String,
    data: Vec<u8>,
) -> domain::Result<()> {
    bucket
        .put(crate::storage::key(key)?, data)
        .http_metadata(HttpMetadata {
            content_type: Some(ty),
            ..Default::default()
        })
        .execute()
        .await
        .map_err(|_| Error::Storage)?
        .ok_or(Error::Storage)?;
    Ok(())
}
async fn upload(bucket: &Bucket, mut req: Request, a: Attachment) -> domain::Result<()> {
    if header(&req, "Content-Type").as_ref() != Some(&a.mime_type) {
        return Err(mime_error());
    }
    let mut input = req.stream().map_err(|_| size_error())?;
    let mut data = Vec::new();
    while let Some(chunk) = input.next().await {
        let chunk = chunk.map_err(|_| size_error())?;
        if data.len() + chunk.len() > a.size_bytes as usize {
            return Err(size_error());
        }
        data.extend_from_slice(&chunk)
    }
    if data.len() != a.size_bytes as usize {
        return Err(size_error());
    }
    store(bucket, &a.storage_key, a.mime_type, data).await
}
pub(super) async fn bytes(bucket: &Bucket, a: &Attachment) -> domain::Result<Vec<u8>> {
    let object = bucket
        .get(crate::storage::key(&a.storage_key)?)
        .execute()
        .await
        .map_err(|_| Error::Storage)?
        .ok_or_else(|| {
            conflict(
                "ATTACHMENT_OBJECT_NOT_FOUND",
                "Uploaded object was not found in storage",
            )
        })?;
    if object.size() != a.size_bytes as u64 {
        return Err(size_error());
    }
    if object.http_metadata().content_type.as_ref() != Some(&a.mime_type) {
        return Err(mime_error());
    }
    let data = object
        .body()
        .ok_or(Error::Storage)?
        .bytes()
        .await
        .map_err(|_| Error::Storage)?;
    if data.len() != a.size_bytes as usize {
        return Err(size_error());
    }
    Ok(data)
}
use super::remote::{Failure, Remote, checked, respond};
use edaya_application::files::{self as flow, BlobStorage};
pub(super) struct Objects<'a>(pub &'a Env);
impl BlobStorage for Objects<'_> {
    async fn read(&self, a: &Attachment) -> domain::Result<Vec<u8>> {
        bytes(&self.0.bucket("FILES").map_err(|_| Error::Storage)?, a).await
    }
    async fn write(&self, key: &str, mime: &str, body: Vec<u8>) -> domain::Result<()> {
        store(
            &self.0.bucket("FILES").map_err(|_| Error::Storage)?,
            key,
            mime.into(),
            body,
        )
        .await
    }
    async fn delete(&self, key: &str) -> domain::Result<()> {
        delete(&self.0.bucket("FILES").map_err(|_| Error::Storage)?, key)
            .await
            .map_err(|_| Error::Storage)
    }
}
struct Copy<'a> {
    objects: Objects<'a>,
    req: SchoolRequest,
}
impl flow::AttachmentCopy for Copy<'_> {
    type Error = Failure;
    type Output = Response;
    fn storage(&self) -> &impl BlobStorage {
        &self.objects
    }
    async fn reserve(&mut self, id: &str, checksum: &str) -> domain::Result<()> {
        let prev = std::mem::replace(&mut self.req.path, "internal-file-reserve".into());
        let body = std::mem::replace(
            &mut self.req.body,
            serde_json::json!({"id":id,"checksum":checksum}),
        );
        let response = dispatch(self.objects.0, &self.req).await;
        self.req.path = prev;
        self.req.body = body;
        match response.map_err(|_| Error::Storage)?.status_code() {
            200 => Ok(()),
            403 => Err(Error::Forbidden),
            _ => Err(Error::Storage),
        }
    }
    async fn attach(&mut self, checksum: String) -> Remote<Response> {
        self.req.body = serde_json::json!([self.req.path, self.req.body, checksum]);
        self.req.path = "internal-file-copy".into();
        let mut result = checked(dispatch(self.objects.0, &self.req).await?)?;
        match result.json::<Effect>().await? {
            Effect::Done(v) => Ok(reply(Ok(v))?),
            _ => Err(Error::Storage.into()),
        }
    }
}

fn grant(env: &Env, req: &SchoolRequest, v: Effect) -> domain::Result<Value> {
    let origin = var(env, "EDAYA_PUBLIC_ORIGIN")?;
    let url = worker::Url::parse(&origin).map_err(|_| Error::Storage)?;
    if url.origin().ascii_serialization() != origin
        || !(url.scheme() == "https"
            || (url.scheme() == "http"
                && matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))))
    {
        return Err(Error::Storage);
    }
    links(env)?.grant(&origin, req, v, now())
}
pub(super) async fn handle(env: &Env, raw: Request, req: SchoolRequest) -> Result<Response> {
    let Ok(bucket) = env.bucket("FILES") else {
        return reply(Err(Error::Storage));
    };
    let mut response = dispatch(env, &req).await?;
    if response.status_code() == 401 && req.path == "internal-file-transfer" {
        // A signed file URL has no bearer session for a client to renew.
        return reply(Err(Error::Forbidden));
    }
    if response.status_code() != 200 {
        return Ok(response);
    }
    match response.json::<Effect>().await? {
        Effect::Bytes(a) if raw.method() == Method::Put => {
            if let Err(err) = upload(&bucket, raw, a).await {
                return reply(Err(err));
            }
            Ok(Response::empty()?.with_status(204))
        }
        Effect::Bytes(a) => {
            let data = match bytes(&bucket, &a).await {
                Ok(v) => v,
                Err(e) => return reply(Err(e)),
            };
            let mut response = Response::from_bytes(data)?;
            response.headers_mut().set("Content-Type", &a.mime_type)?;
            response
                .headers_mut()
                .set("Cache-Control", "private, no-store")?;
            response
                .headers_mut()
                .set("X-Content-Type-Options", "nosniff")?;
            Ok(response)
        }
        Effect::Copy(a) => respond(
            flow::copy(
                &mut Copy {
                    objects: Objects(env),
                    req,
                },
                &a,
            )
            .await,
        ),
        Effect::Done(v) => reply(Ok(v)),
        effect => {
            let grant = grant(env, &req, effect);
            if req.path.ends_with("/content")
                && let Ok(data) = &grant
                && let Some(url) = data["downloadUrl"].as_str()
            {
                let mut response = Response::empty()?.with_status(302);
                response.headers_mut().set("Location", url)?;
                response
                    .headers_mut()
                    .set("Cache-Control", "private, no-store")?;
                Ok(response)
            } else {
                reply(grant)
            }
        }
    }
}
struct Disposal<'a> {
    state: &'a State,
    env: &'a Env,
    id: &'a SchoolId,
    repo: Store<Driver>,
}
impl edaya_application::files::Disposal for Disposal<'_> {
    type Error = worker::Error;
    fn due(&self) -> Result<Option<(String, domain::Instant)>> {
        edaya_school::services::documents::files::due(&self.repo, self.id)
            .map_err(|_| worker::Error::RustError("Cleanup unavailable".into()))
    }
    async fn reserve(&self, key: &str) -> Result<bool> {
        use edaya_school::services::documents::files::due;
        let claim = key.to_owned();
        let owner = self.id.clone();
        edaya_sqlite_do::transaction(self.state, move |db| {
            let repo = Store::open(&db, &owner)?;
            if !matches!(due(&repo,&owner)?,Some((ref current,at)) if current==&claim && at<=now())
            {
                return Ok(false);
            }
            db.execute(
                "INSERT OR IGNORE INTO object_disposals VALUES(?)",
                &[&claim],
            )?;
            Ok(true)
        })
        .await
        .map_err(|_| worker::Error::RustError("Cleanup unavailable".into()))
    }
    async fn delete(&self, key: &str) -> Result<()> {
        delete(&self.env.bucket("FILES")?, key).await
    }
    async fn finish(&self, key: String) -> Result<bool> {
        use edaya_school::ports::documents::Files;
        let school = self.id.clone();
        let result = access::guarded(self.state, self.env, move |db| {
            db.execute("DELETE FROM object_disposals WHERE key=?", &[&key])?;
            Store::open(db, &school)?.disposed(&key)?;
            Ok(Value::Null)
        })
        .await?;
        Ok(result.status_code() == 200)
    }
}
pub(super) async fn cleanup(env: &Env, state: &State, id: &SchoolId) -> Result<()> {
    let repo = Store::open(Driver(state.storage().sql()), id)
        .map_err(|_| worker::Error::RustError("Cleanup unavailable".into()))?;
    let job = edaya_application::files::cleanup(
        &Disposal {
            env,
            state,
            id,
            repo,
        },
        now,
    )
    .await?;
    if let Some(delay) = job.delay_ms(now()) {
        wake_before(state, delay.min(86400000)).await?;
    }
    Ok(())
}
