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
async fn copy(
    env: &Env,
    bucket: &Bucket,
    req: &mut SchoolRequest,
    a: &Attachment,
) -> domain::Result<String> {
    let data = bytes(bucket, a).await?;
    let checksum = edaya_http::files::validate(a, &data)?;
    let file = a.accept(&checksum)?;
    let previous = std::mem::replace(&mut req.path, "internal-file-reserve".into());
    let body = std::mem::replace(
        &mut req.body,
        serde_json::json!({"id":a.id,"checksum":checksum}),
    );
    let reservation = dispatch(env, req).await;
    req.path = previous;
    req.body = body;
    let status = reservation.map_err(|_| Error::Storage)?.status_code();
    if status != 200 {
        return Err(if status == 403 {
            Error::Forbidden
        } else {
            Error::Storage
        });
    }
    store(bucket, &file.storage_key, file.mime_type, data).await?;
    Ok(checksum)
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
pub(super) async fn handle(env: &Env, raw: Request, mut req: SchoolRequest) -> Result<Response> {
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
        Effect::Copy(a) => {
            // Only this adapter can reach the internal commit route. No external I/O runs inside a school transaction.
            let checksum = match copy(env, &bucket, &mut req, &a).await {
                Ok(v) => v,
                Err(e) => return reply(Err(e)),
            };
            req.body = serde_json::json!([req.path, req.body, checksum]);
            req.path = "internal-file-copy".into();
            let mut result = dispatch(env, &req).await?;
            if result.status_code() != 200 {
                return Ok(result);
            }
            match result.json::<Effect>().await? {
                Effect::Done(v) => {
                    let _ = delete(&bucket, &a.storage_key).await;
                    reply(Ok(v))
                }
                _ => reply(Err(Error::Storage)),
            }
        }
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
pub(super) async fn cleanup(env: &Env, state: &State, id: &SchoolId) -> Result<()> {
    use edaya_school::{ports::documents::Files, services::documents::files::due};
    let unavailable = |_| worker::Error::RustError("Cleanup unavailable".into());
    let repo = Store::open(Driver(state.storage().sql()), id).map_err(unavailable)?;
    for _ in 0..8 {
        let Some((key, at)) = due(&repo, id).map_err(unavailable)? else {
            return Ok(());
        };
        let wait = (at - now()).num_milliseconds();
        if wait > 0 {
            return wake_before(state, wait.min(86400000)).await;
        }
        // Reserve disposal before the network call. A delayed upload or
        // render cannot race a cleanup and attach a key being removed.
        let claim = key.clone();
        let owner = id.clone();
        let reserved = edaya_sqlite_do::transaction(state, move |db| {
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
        .map_err(unavailable)?;
        if !reserved {
            continue;
        }
        delete(&env.bucket("FILES")?, &key).await?;
        // If the object stops before this commit, repeating the delete is safe.
        let school = id.clone();
        let result = access::guarded(state, env, move |db| {
            db.execute("DELETE FROM object_disposals WHERE key=?", &[&key])?;
            Store::open(db, &school)?.disposed(&key)?;
            Ok(Value::Null)
        })
        .await?;
        if result.status_code() != 200 {
            return wake_before(state, 60000).await;
        }
    }
    wake_before(state, 1000).await
}
