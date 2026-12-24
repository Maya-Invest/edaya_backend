use super::*;
use domain::documents::{Work, files::Attachment};
use edaya_application::{
    documents::{self as flow, Claim, RenderFailure, Rendered, UNAVAILABLE},
    jobs::JobOutcome,
};
use edaya_school::services::documents::finish;
struct Documents<'a> {
    storage: files::Objects<'a>,
    state: &'a State,
    id: &'a SchoolId,
}
impl flow::DocumentRenderer for Documents<'_> {
    fn data_uri(&self, mime: &str, data: &[u8]) -> String {
        edaya_http::files::data_uri(mime, data)
    }
    async fn pdf(&self, packet: &Value) -> Rendered<Vec<u8>> {
        pdf(self.storage.0, packet).await.map_err(|failure| {
            worker::console_error!(
                "document.render_failed template={} {}",
                packet["document"]["templateKey"]
                    .as_str()
                    .unwrap_or("unknown"),
                failure
            );
            UNAVAILABLE
        })
    }
}
impl flow::DocumentProcessing for Documents<'_> {
    type Error = worker::Error;
    fn storage(&self) -> &impl edaya_application::files::BlobStorage {
        &self.storage
    }
    async fn claim(&self) -> Result<Claim> {
        let (id, state, env) = (self.id, self.state, self.storage.0);
        let school = id.clone();
        let mut result = access::guarded(state, env, move |db| {
            let repo = Store::open(db, &school)?;
            serde_json::to_value(flow::claim(&repo, now())?).map_err(|_| Error::Storage)
        })
        .await?;
        if result.status_code() != 200 {
            return Ok(Claim::Pending);
        }
        result.json().await
    }
    async fn ensure_recovery(&self) -> Result<()> {
        wake_before(self.state, 61_000).await
    }
    async fn finish(&self, job: Work, output: Rendered<Attachment>) -> Result<()> {
        let (id, state, env) = (self.id, self.state, self.storage.0);
        let school = id.clone();
        let mut committed = access::guarded(state, env, move |db| {
            let repo = Store::open(db, &school)?;
            finish(&repo, job.clone(), output.clone(), now())?;
            Ok(Value::Bool(true))
        })
        .await?;
        if committed.status_code() != 200 || !committed.json::<bool>().await? {
            worker::console_error!("Document job commit interrupted")
        }
        Ok(())
    }
}
pub(super) async fn advance(env: &Env, state: &State, id: &SchoolId) -> Result<bool> {
    let host = Documents {
        storage: files::Objects(env),
        state,
        id,
    };
    Ok(flow::advance(&host).await? != JobOutcome::Complete)
}
async fn pdf(env: &Env, data: &Value) -> std::result::Result<Vec<u8>, RenderFailure> {
    let mut response = request(env, data).await?;
    let status = response.status_code();
    if status != 200 {
        // Ignore an unreadable or oversized explanation. The status still helps.
        let body = read(&mut response, 16 * 1024).await.unwrap_or_default();
        return Err(RenderFailure::refused(
            status,
            &String::from_utf8_lossy(&body),
            data,
        ));
    }
    let bytes = read(&mut response, flow::MAX_PDF).await?;
    if !bytes.starts_with(b"%PDF-") {
        return Err(RenderFailure::at("signature"));
    }
    Ok(bytes)
}
async fn read(
    response: &mut Response,
    limit: usize,
) -> std::result::Result<Vec<u8>, RenderFailure> {
    let mut input = response.stream().map_err(|_| RenderFailure::at("body"))?;
    let mut bytes = vec![];
    while let Some(chunk) = input.next().await {
        let data = chunk.map_err(|_| RenderFailure::at("body"))?;
        if bytes.len() + data.len() > limit {
            return Err(RenderFailure::at("size"));
        }
        bytes.extend_from_slice(&data)
    }
    Ok(bytes)
}
async fn request(env: &Env, data: &Value) -> std::result::Result<Response, RenderFailure> {
    use worker::js_sys::{Function, JSON, Promise, Reflect};
    let thrown = |step| {
        move |error: JsValue| {
            let message = Reflect::get(&error, &"message".into())
                .ok()
                .and_then(|v| v.as_string())
                .or_else(|| error.as_string())
                .unwrap_or_default();
            RenderFailure::thrown(step, &message, data)
        }
    };
    let html = edaya_formats::print::html(data).ok_or_else(|| RenderFailure::at("template"))?;
    let landscape = matches!(
        data["document"]["templateKey"].as_str(),
        Some("class-timetable.v1" | "teacher-timetable.v1" | "annual-report-card.v1")
    );
    let options = serde_json::json!({"html":html,"pdfOptions":{"format":"a4","printBackground":true,"landscape":landscape,"margin":{"top":"15mm","bottom":"15mm","left":"14mm","right":"14mm"}}});
    #[cfg(feature = "local-fixtures")]
    if env.service("TEST_TRANSPORT").is_ok() {
        return super::providers::fixture(env, "pdf", &options)
            .await
            .map_err(|_| RenderFailure::at("fixture"));
    }
    let browser = Reflect::get(env, &"BROWSER".into()).map_err(thrown("binding"))?;
    let action = Reflect::get(&browser, &"quickAction".into())
        .map_err(thrown("binding"))?
        .dyn_into::<Function>()
        .map_err(|_| RenderFailure::at("action"))?;
    let params = JSON::parse(&options.to_string()).map_err(|_| RenderFailure::at("options"))?;
    let promise = action
        .call2(&browser, &"pdf".into(), &params)
        .map_err(thrown("call"))?
        .dyn_into::<Promise>()
        .map_err(|_| RenderFailure::at("promise"))?;
    let response = wasm_bindgen_futures::JsFuture::from(promise)
        .await
        .map_err(thrown("render"))?;
    Ok(Response::from(
        response
            .dyn_into::<worker::web_sys::Response>()
            .map_err(|_| RenderFailure::at("result"))?,
    ))
}
