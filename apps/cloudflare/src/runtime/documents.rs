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
        // The status is enough if the explanation is slow, unreadable or too big.
        let body = {
            let body = std::pin::pin!(read(&mut response, 16 * 1024));
            let limit = worker::Delay::from(std::time::Duration::from_secs(1));
            match futures_util::future::select(body, std::pin::pin!(limit)).await {
                futures_util::future::Either::Left((body, _)) => body.unwrap_or_default(),
                futures_util::future::Either::Right(_) => vec![],
            }
        };
        return Err(RenderFailure::refused(
            status,
            &String::from_utf8_lossy(&body),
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
#[wasm_bindgen]
extern "C" {
    type Browser;
    // Call the method on the binding itself. Function.call on an RPC method
    // asks the remote service for a method named "call".
    #[wasm_bindgen(method, catch, js_name = quickAction)]
    fn quick_action(
        this: &Browser,
        action: &str,
        options: &JsValue,
    ) -> std::result::Result<JsValue, JsValue>;
}
async fn request(env: &Env, data: &Value) -> std::result::Result<Response, RenderFailure> {
    use worker::js_sys::{JSON, Promise, Reflect};
    let thrown = |step| {
        move |error: JsValue| {
            let message = Reflect::get(&error, &"message".into())
                .ok()
                .and_then(|v| v.as_string())
                .or_else(|| error.as_string())
                .unwrap_or_default();
            RenderFailure::thrown(step, &message)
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
    let browser = Reflect::get(env, &"BROWSER".into())
        .map_err(thrown("binding"))?
        .unchecked_into::<Browser>();
    let params = JSON::parse(&options.to_string()).map_err(|_| RenderFailure::at("options"))?;
    let answer = browser
        .quick_action("pdf", &params)
        .map_err(thrown("call"))?;
    // An RPC call returns a thenable that is not an instance of Promise.
    let response = wasm_bindgen_futures::JsFuture::from(Promise::resolve(&answer))
        .await
        .map_err(thrown("render"))?;
    Ok(Response::from(
        response
            .dyn_into::<worker::web_sys::Response>()
            .map_err(|_| RenderFailure::at("result"))?,
    ))
}
