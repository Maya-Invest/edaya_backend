use crate::checksum;
use crate::{files::BlobStorage, jobs::JobOutcome};
use edaya_school::domain::documents::{Work, files::Attachment};
use serde_json::{Map, Value};
mod failure;
pub use failure::RenderFailure;
pub const UNAVAILABLE: &str = "DOCUMENT_RENDER_UNAVAILABLE";
const STORAGE: &str = "DOCUMENT_STORAGE_UNAVAILABLE";
const MISSING: &str = "DOCUMENT_ASSET_MISSING";
pub const MAX_PDF: usize = 25 * 1024 * 1024;
pub type Rendered<T> = Result<T, &'static str>;
pub trait DocumentRenderer {
    fn data_uri(&self, mime: &str, data: &[u8]) -> String;
    async fn pdf(&self, packet: &Value) -> Rendered<Vec<u8>>;
}
pub async fn render(
    storage: &impl BlobStorage,
    renderer: &impl DocumentRenderer,
    job: &Work,
) -> Rendered<Attachment> {
    let mut assets = Map::new();
    let mut size = 0;
    for (slot, a) in &job.packet.assets {
        let bytes = storage.read(a).await.map_err(|_| MISSING)?;
        if a.checksum.as_ref() != Some(&checksum(&bytes)) {
            return Err(MISSING);
        }
        let uri = renderer.data_uri(&a.mime_type, &bytes);
        size += uri.len();
        if size > 8_388_608 {
            return Err(MISSING);
        }
        assets.insert(slot.clone(), Value::String(uri));
    }
    let packet = serde_json::json!({"document":job.packet.projection,"facts":job.packet.facts,"assets":assets});
    let bytes = renderer.pdf(&packet).await?;
    if bytes.len() > MAX_PDF || !bytes.starts_with(b"%PDF-") {
        return Err(UNAVAILABLE);
    }
    let mut file = job.file.clone();
    file.size_bytes = bytes.len() as u32;
    file.checksum = Some(checksum(&bytes));
    storage
        .write(&file.storage_key, &file.mime_type, bytes)
        .await
        .map_err(|_| STORAGE)?;
    Ok(file)
}

#[derive(serde::Serialize, serde::Deserialize)]
pub enum Claim {
    Idle,
    Pending,
    Acquired(Box<Work>),
}
pub trait DocumentProcessing: DocumentRenderer {
    type Error;
    fn storage(&self) -> &impl BlobStorage;
    async fn claim(&self) -> Result<Claim, Self::Error>;
    async fn ensure_recovery(&self) -> Result<(), Self::Error>;
    async fn finish(&self, work: Work, output: Rendered<Attachment>) -> Result<(), Self::Error>;
}
pub async fn advance<H: DocumentProcessing>(host: &H) -> Result<JobOutcome, H::Error> {
    let job = match host.claim().await? {
        Claim::Idle => return Ok(JobOutcome::Complete),
        Claim::Pending => return Ok(JobOutcome::Continue),
        Claim::Acquired(job) => job,
    };
    host.ensure_recovery().await?;
    let output = render(host.storage(), host, &job).await;
    host.finish(*job, output).await?;
    Ok(JobOutcome::Continue)
}

pub fn claim(
    repo: &impl edaya_school::ports::documents::Documents,
    now: edaya_kernel::Instant,
) -> edaya_kernel::Result<Claim> {
    Ok(match edaya_school::services::documents::claim(repo, now)? {
        Some(job) => Claim::Acquired(Box::new(job)),
        None if repo.has_render_lease()? => Claim::Pending,
        None => Claim::Idle,
    })
}
