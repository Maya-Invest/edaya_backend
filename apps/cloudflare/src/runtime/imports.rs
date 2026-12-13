use super::*;
use edaya_school::services::imports as app;
use serde_json::json;
async fn dispatch(env: &Env, req: &SchoolRequest) -> Result<Response> {
    let stub = env
        .durable_object("SCHOOLS")?
        .get_by_name(req.school.as_str())?;
    internal(stub, serde_json::to_string(req)?).await
}
async fn submit(env: &Env, mut req: SchoolRequest) -> Result<Response> {
    let (input, bytes) = match edaya_http::imports::decode_upload(&mut req.body) {
        Ok(v) => v,
        Err(e) => return reply(Err(e)),
    };
    req.path = "internal-import-authorization".into();
    let mut auth = dispatch(env, &req).await?;
    if auth.status_code() != 200 {
        return Ok(auth);
    }
    let revision: String = auth.json().await?;
    let name = input.file_name.to_ascii_lowercase();
    let (path, mime) = if name.ends_with(".csv") {
        ("parse/source.csv", "text/csv")
    } else if name.ends_with(".xlsx") {
        (
            "parse/source.xlsx",
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        )
    } else {
        return reply(Err(domain::imports::violation("IMPORT_FORMAT_UNSUPPORTED")));
    };
    let parsed = match edaya_formats::parse(path.ends_with("xlsx"), &bytes) {
        Ok(data) => data,
        Err(code) => return reply(Err(domain::imports::violation(code))),
    };
    let hash = edaya_http::files::document_checksum(&bytes);
    let key = format!(
        "schools/{}/imports/{}/{}",
        req.school, input.batch_id, revision
    );
    let bucket = env.bucket("FILES")?;
    if let Err(e) = files::store(&bucket, &key, mime.into(), bytes).await {
        return reply(Err(e));
    }
    req.path = "internal-import-parsed".into();
    // Move the normalized table into the request without cloning its cells.
    req.body = json!({"input":input,"revisionId":revision,"sha256":hash});
    req.body["parsed"] = parsed;
    let mut saved = dispatch(env, &req).await?;
    if saved.status_code() != 200 {
        if saved.status_code() < 500 {
            files::delete(&bucket, &key).await?
        }
        return Ok(saved);
    }
    let file: Value = saved.json().await?;
    if file["id"] != revision {
        files::delete(&bucket, &key).await?
    }
    reply(Ok(file))
}
pub(super) async fn handle(env: &Env, req: SchoolRequest) -> Result<Response> {
    let result = match req.path.as_str() {
        "/core/imports/submit" => submit(env, req).await?,
        "/core/imports/template" | "/core/imports/export" | "/core/imports/report" => {
            let mut table = dispatch(env, &req).await?;
            if table.status_code() == 200 {
                reply(
                    edaya_formats::serialize(&table.json().await?)
                        .map_err(domain::imports::violation),
                )?
            } else {
                table
            }
        }
        _ => dispatch(env, &req).await?,
    };
    let headers = result.headers().clone();
    headers.set("Cache-Control", "private, no-store")?;
    headers.set("Vary", "Authorization")?;
    Ok(result.with_headers(headers))
}
pub(super) async fn advance(state: &State, id: &SchoolId) -> Result<bool> {
    for _ in 0..10 {
        let school = id.clone();
        let failure = Rc::new(RefCell::new(None));
        let marker = failure.clone();
        let mut response = transact(state, move |db| {
            let store = Store::open(db, &school)?;
            let at = now();
            let issuer = edaya_school::services::onboarding::link::Issuer {
                vault: &edaya_http::invitation::Security(None),
                policy: None,
                methods: Default::default(),
                now: at,
            };
            let more = app::advance(&store, &issuer, at, |attempt| {
                marker.replace(Some(attempt));
            })?;
            Ok(Value::Bool(more))
        })
        .await?;
        if response.status_code() == 200 {
            if !response.json::<bool>().await? {
                return Ok(false);
            }
        } else if let Some(attempt) = failure.take() {
            let school = id.clone();
            let recovery = transact(state, move |db| {
                app::failed(&Store::open(db, &school)?, attempt, now())?;
                Ok(Value::Null)
            })
            .await?;
            if recovery.status_code() != 200 {
                return Ok(true);
            }
        } else {
            return Ok(true);
        }
    }
    Ok(true)
}
