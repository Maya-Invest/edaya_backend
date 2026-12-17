//! Ingest the school's ordered changes in a platform transaction.
use crate::{
    domain::{Error, Instant, Result, projections::*},
    ports::PlatformChanges,
};
pub use edaya_kernel::projections::language;

pub fn ingest(repo: &impl PlatformChanges, batch: Batch, now: Instant) -> Result<()> {
    let school = &batch.school;
    if batch.through <= repo.watermark(school)? {
        return Ok(());
    }
    for event in batch.changes {
        match event {
            Change::Membership(subject) => repo.add_membership(school, &subject)?,
            Change::Delivery(d) => {
                if d.message.summary.school_id != *school {
                    return Err(Error::Forbidden);
                }
                repo.update_delivery(&d)?
            }
            Change::Usage(day) => repo.active_day(school, day)?,
            Change::Failed(f) => repo.failed(school, &f, now)?,
            Change::Resolved(id) => repo.resolved(school, &id)?,
        }
    }
    repo.advance_watermark(school, batch.through)
}

pub fn revocation(
    repo: &impl crate::ports::Ledger,
    subject: &crate::domain::SubjectId,
    event: &crate::domain::operators::accounts::Event,
) -> Result<()> {
    if &event.actor_id != subject {
        return Err(Error::Forbidden);
    }
    repo.project_revocation(event)
}

/// A pending operations retry is eligible only under the school's current
/// policy. Leave the ticket pending on any lookup or publication failure.
pub fn next_retry(
    repo: &(impl PlatformChanges + crate::ports::Administration),
) -> Result<Option<(Ticket, crate::domain::Effective)>> {
    let Some(ticket) = repo.pending_retry()? else {
        return Ok(None);
    };
    let policy = super::policies::require_active(repo, &ticket.school)?;
    Ok(Some((ticket, policy)))
}
