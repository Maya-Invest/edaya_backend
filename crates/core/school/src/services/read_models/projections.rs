//! School-side recovery of failed work requested by Platform.
use crate::domain::read_models::projections::Source;
use crate::domain::*;
use crate::ports::{assessments::Grading, documents::Documents, read_models::SchoolChanges};
use edaya_kernel::projections::Ticket;
use edaya_kernel::projections::{LanguageChange, LanguageStore};

/// A directory entry is only a hint. Check live membership before copying a preference.
pub fn language(
    repo: &(impl crate::ports::access::Profiles + LanguageStore),
    subject: &SubjectId,
    change: LanguageChange,
) -> Result<()> {
    if repo.profiles(subject)?.is_empty() {
        return Ok(());
    }
    edaya_kernel::projections::language(repo, subject, change)
}

pub fn retry(
    repo: &(impl SchoolChanges + Documents + Grading),
    policy: &edaya_kernel::policy::Effective,
    ticket: &Ticket,
    now: Instant,
) -> Result<bool> {
    let school = repo.school_info()?;
    if !policy.active || policy.school_id != school.id || ticket.school != school.id {
        return Err(Error::Forbidden);
    }
    let Some(source) = repo.operation(&ticket.id)? else {
        return Ok(true);
    };
    match source {
        Source::Document(id) => {
            if let Some(mut packet) = repo.packet(&id)?
                && packet.projection.status == "failed"
            {
                match crate::services::documents::restart(repo, &mut packet, now) {
                    Ok(()) => repo.write_packet(&packet)?,
                    Err(Error::Storage) => return Err(Error::Storage),
                    Err(_) => return Ok(false),
                }
            }
        }
        Source::Grading(id, year) => {
            let Some(mut level) = repo
                .grades()?
                .into_iter()
                .find(|v| v.id == id && v.school_id == ticket.school)
            else {
                return Ok(false);
            };
            if let Some(policy) = level
                .policy(&year)
                .filter(|p| p.status.as_deref() == Some("failed"))
            {
                let revision = policy.revision;
                let p = level
                    .grading_policies
                    .iter_mut()
                    .find(|p| p.academic_year_id == year && p.revision == revision)
                    .ok_or(Error::Storage)?;
                p.work_id = Some(repo.generate_id());
                p.failure_code = None;
                p.status = Some("updating".into());
                repo.update_grade(&level)?;
            }
        }
    }
    repo.resolved(&ticket.id)?;
    Ok(true)
}

/// Retain recent delivery details. A non-zero result means another bounded
/// cleanup transaction is required for the same retention policy.
pub fn expire_delivery_details(
    repo: &impl SchoolChanges,
    now: Instant,
    days: std::num::NonZeroU16,
) -> Result<bool> {
    let cutoff = now
        .checked_sub_signed(chrono::Duration::days(days.get().into()))
        .ok_or(Error::Storage)?;
    repo.expire_details(cutoff)
}
