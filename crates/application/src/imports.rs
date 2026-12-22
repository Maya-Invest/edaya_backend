//! A reserved source can only be discarded after definite rejection or replay.
use crate::checksum;
use crate::files::BlobStorage;
use edaya_school::domain::{
    Error, SchoolId,
    imports::{FileRevision, Parsed, Upload, violation},
};
pub trait TabularCodec {
    fn parse(&self, workbook: bool, data: &[u8]) -> Result<Parsed, Error>;
}
pub enum SaveFailure<E> {
    Rejected(E),
    Unknown(E),
}
pub trait ImportProcessing: TabularCodec {
    type Error: From<Error>;
    fn storage(&self) -> &impl BlobStorage;
    async fn authorize(&mut self, input: &Upload) -> Result<String, Self::Error>;
    async fn save(
        &mut self,
        input: Upload,
        parsed: Parsed,
        digest: String,
        revision: &str,
    ) -> Result<FileRevision, SaveFailure<Self::Error>>;
}
pub async fn submit<H: ImportProcessing>(
    host: &mut H,
    school: &SchoolId,
    input: Upload,
    bytes: Vec<u8>,
) -> Result<FileRevision, H::Error> {
    let revision = host.authorize(&input).await?;
    let name = input.file_name.to_ascii_lowercase();
    let (workbook, mime) = if name.ends_with(".csv") {
        (false, "text/csv")
    } else if name.ends_with(".xlsx") {
        (
            true,
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        )
    } else {
        return Err(violation("IMPORT_FORMAT_UNSUPPORTED").into());
    };
    let parsed = host.parse(workbook, &bytes)?;
    let digest = checksum(&bytes);
    let key = object_key(school, &input.batch_id, &revision);
    host.storage().write(&key, mime, bytes).await?;
    match host.save(input, parsed, digest, &revision).await {
        Ok(file) => {
            if file.id != revision {
                host.storage().delete(&key).await?;
            }
            Ok(file)
        }
        Err(SaveFailure::Rejected(e)) => {
            host.storage().delete(&key).await?;
            Err(e)
        }
        Err(SaveFailure::Unknown(e)) => Err(e),
    }
}

use crate::jobs::JobOutcome;
use edaya_kernel::Instant;

// One step owns a transaction, including any indivisible relationship group.
// Bound work even when the host clock doesn't advance between commits.
const MAX_STEPS: usize = 100;
const TURN_MS: i64 = 100;
const RESUME_MS: i64 = 20;

/// A failed write has already rolled back before the failure marker can run.
pub enum Step<T> {
    Idle,
    Applied,
    RolledBack(Option<T>),
}

pub async fn advance<T, E>(
    mut step: impl AsyncFnMut() -> Result<Step<T>, E>,
    mut mark_failed: impl AsyncFnMut(T) -> Result<bool, E>,
    now: impl Fn() -> Instant,
) -> Result<JobOutcome, E> {
    let start = now();
    for _ in 0..MAX_STEPS {
        match step().await? {
            Step::Idle => return Ok(JobOutcome::Complete),
            Step::Applied => {}
            Step::RolledBack(Some(attempt)) => {
                if !mark_failed(attempt).await? {
                    return Ok(JobOutcome::Continue);
                }
            }
            Step::RolledBack(None) => return Ok(JobOutcome::Continue),
        }
        // Yield only between transactions. A rollback without a durable
        // failure marker above retains the normal one-second retry delay.
        if (now() - start).num_milliseconds() >= TURN_MS {
            break;
        }
    }
    Ok(JobOutcome::ResumeAt(
        Instant::from_timestamp_millis(now().timestamp_millis() + RESUME_MS).unwrap_or_else(now),
    ))
}

fn object_key(school: &SchoolId, batch: &str, revision: &str) -> String {
    format!("schools/{school}/imports/{batch}/{revision}")
}
pub async fn cleanup<E>(
    school: &SchoolId,
    mut pending: impl FnMut() -> Result<Option<(String, String)>, E>,
    mut delete: impl AsyncFnMut(String) -> Result<(), E>,
    mut acknowledge: impl FnMut(&str) -> Result<(), E>,
) -> Result<(), E> {
    for _ in 0..8 {
        let Some((batch, revision)) = pending()? else {
            break;
        };
        delete(object_key(school, &batch, &revision)).await?;
        acknowledge(&revision)?;
    }
    Ok(())
}
