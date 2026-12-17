//! A failed publication leaves the durable cursor intact. A repeated
//! invocation submits the same identity, even after a lost acknowledgement.
use crate::jobs::JobOutcome;

pub async fn drain<T, A, E>(
    limit: usize,
    mut pending: impl FnMut() -> Result<Option<T>, E>,
    mut publish: impl AsyncFnMut(&T) -> Result<A, E>,
    mut acknowledge: impl AsyncFnMut(T, A) -> Result<(), E>,
) -> Result<JobOutcome, E> {
    for _ in 0..limit {
        let Some(change) = pending()? else {
            return Ok(JobOutcome::Complete);
        };
        let receipt = publish(&change).await?;
        acknowledge(change, receipt).await?;
    }
    Ok(JobOutcome::Continue)
}
