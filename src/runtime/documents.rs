use super::*;
use domain::{documents::Work, files::Attachment};
use edaya_application::documents::{claim, finish};
use edaya_http::files::{data_uri, document_checksum};
const UNAVAILABLE: &str = "DOCUMENT_RENDER_UNAVAILABLE";
const STORAGE: &str = "DOCUMENT_STORAGE_UNAVAILABLE";
async fn render(env: &Env, job: &Work) -> std::result::Result<Attachment, &'static str> {
    let bucket = env.bucket("FILES").map_err(|_| STORAGE)?;
    let mut assets = serde_json::Map::new();
    let mut size = 0;
    for (slot, a) in &job.packet.assets {
        let data = files::bytes(&bucket, a)
            .await
            .map_err(|_| "DOCUMENT_ASSET_MISSING")?;
        if a.checksum.as_ref() != Some(&document_checksum(&data)) {
            return Err("DOCUMENT_ASSET_MISSING");
        }
        let uri = data_uri(&a.mime_type, &data);
        size += uri.len();
        if size > 8_388_608 {
            return Err("DOCUMENT_ASSET_MISSING");
        }
        assets.insert(slot.clone(), Value::String(uri));
    }
    let data = serde_json::json!({"document":job.packet.projection,"facts":job.packet.facts,"assets":assets});
    let mut response = pdf(env, &data).await?;
    if response.status_code() != 200 {
        return Err(UNAVAILABLE);
    }
    let mut input = response.stream().map_err(|_| UNAVAILABLE)?;
    let mut bytes = vec![];
    while let Some(chunk) = input.next().await {
        let data = chunk.map_err(|_| UNAVAILABLE)?;
        if bytes.len() + data.len() > 25 * 1024 * 1024 {
            return Err(UNAVAILABLE);
        }
        bytes.extend_from_slice(&data)
    }
    if !bytes.starts_with(b"%PDF-") {
        return Err(UNAVAILABLE);
    }
    let mut file = job.file.clone();
    file.checksum = Some(document_checksum(&bytes));
    file.size_bytes = bytes.len() as u32;
    files::store(&bucket, &file.storage_key, file.mime_type.clone(), bytes)
        .await
        .map_err(|_| STORAGE)?;
    Ok(file)
}
pub(super) async fn advance(env: &Env, state: &State, id: &SchoolId) -> Result<bool> {
    let school = id.clone();
    let mut result = transact(state, move |db| {
        let repo = Store::open(db, &school)?;
        let item = claim(&repo, now())?;
        if item.is_none() && !repo.has_render_lease()? {
            return Ok(Value::Null);
        }
        match item {
            Some(job) => serde_json::to_value(job).map_err(|_| Error::Storage),
            None => Ok(Value::Bool(true)),
        }
    })
    .await?;
    if result.status_code() != 200 {
        return Ok(true);
    }
    let raw = result.json::<Value>().await?;
    if raw.is_null() {
        return Ok(false);
    }
    if raw == Value::Bool(true) {
        return Ok(true);
    }
    let job: Work = serde_json::from_value(raw)?;
    super::wake_before(state, 61_000).await?;
    let output = render(env, &job).await;
    let school = id.clone();
    let mut committed = transact(state, move |db| {
        let repo = Store::open(db, &school)?;
        if finish(&repo, job, output, now())? {
            edaya_application::notifications::materialize(&repo, now())?;
        }
        Ok(Value::Bool(true))
    })
    .await?;
    if committed.status_code() != 200 || !committed.json::<bool>().await? {
        worker::console_error!("Document job commit interrupted")
    }
    Ok(true)
}

async fn pdf(env: &Env, data: &Value) -> std::result::Result<Response, &'static str> {
    #[cfg(feature = "local-fixtures")]
    if env.durable_object("IDENTITY_DB").is_err() {
        let mut init = RequestInit::new();
        init.with_method(Method::Post)
            .with_body(Some(data.to_string().into()));
        let mut req = Request::new_with_init("https://documents.internal/render", &init)
            .map_err(|_| UNAVAILABLE)?;
        req.headers_mut()
            .map_err(|_| UNAVAILABLE)?
            .set("Content-Type", "application/json")
            .map_err(|_| UNAVAILABLE)?;
        let response = env
            .service("DOCUMENT_RENDERER")
            .map_err(|_| UNAVAILABLE)?
            .fetch_request(req)
            .await
            .map_err(|_| UNAVAILABLE)?;

        return Ok(response);
    }
    use worker::js_sys::{Function, JSON, Promise, Reflect};
    let html = edaya_formats::print::html(data).ok_or(UNAVAILABLE)?;
    let landscape = matches!(
        data["document"]["templateKey"].as_str(),
        Some("class-timetable.v1" | "teacher-timetable.v1" | "annual-report-card.v1")
    );
    let options = serde_json::json!({"html":html,"pdfOptions":{"format":"a4","printBackground":true,"landscape":landscape,"margin":{"top":"15mm","bottom":"15mm","left":"14mm","right":"14mm"}}});
    #[cfg(feature = "local-fixtures")]
    if env.service("TEST_TRANSPORT").is_ok() {
        return super::providers::fixture(env, "pdf", &options)
            .await
            .map_err(|_| UNAVAILABLE);
    }
    let browser = Reflect::get(env, &"BROWSER".into()).map_err(|_| UNAVAILABLE)?;
    let action = Reflect::get(&browser, &"quickAction".into())
        .map_err(|_| UNAVAILABLE)?
        .dyn_into::<Function>()
        .map_err(|_| UNAVAILABLE)?;
    let params = JSON::parse(&options.to_string()).map_err(|_| UNAVAILABLE)?;
    let promise = action
        .call2(&browser, &"pdf".into(), &params)
        .map_err(|_| UNAVAILABLE)?
        .dyn_into::<Promise>()
        .map_err(|_| UNAVAILABLE)?;
    let response = wasm_bindgen_futures::JsFuture::from(promise)
        .await
        .map_err(|_| UNAVAILABLE)?;
    Ok(Response::from(
        response
            .dyn_into::<worker::web_sys::Response>()
            .map_err(|_| UNAVAILABLE)?,
    ))
}
