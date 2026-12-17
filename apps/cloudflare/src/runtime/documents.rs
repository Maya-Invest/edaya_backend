use super::*;
use domain::documents::{Work, files::Attachment};
use edaya_application::{
    documents::{self as flow, Claim, Rendered, UNAVAILABLE},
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
        let mut response = pdf(self.storage.0, packet).await?;
        if response.status_code() != 200 {
            return Err(UNAVAILABLE);
        }
        let mut input = response.stream().map_err(|_| UNAVAILABLE)?;
        let mut bytes = vec![];
        while let Some(chunk) = input.next().await {
            let data = chunk.map_err(|_| UNAVAILABLE)?;
            if bytes.len() + data.len() > flow::MAX_PDF {
                return Err(UNAVAILABLE);
            }
            bytes.extend_from_slice(&data)
        }
        Ok(bytes)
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
async fn pdf(env: &Env, data: &Value) -> std::result::Result<Response, &'static str> {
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
