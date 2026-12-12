use crate::{documents::Documents, grading::Grading};
use edaya_domain::{projection::*, *};

pub trait SchoolChanges {
    fn seen(&self, at: Instant) -> Result<bool>;
    fn changes(&self, school: &SchoolId) -> Result<Option<Batch>>;
    fn acknowledge(&self, through: u64) -> Result<()>;
    fn operation(&self, id: &str) -> Result<Option<Source>>;
    fn resolved(&self, id: &str) -> Result<()>;
    fn expire_details(&self, before: Instant) -> Result<bool>;
}
pub trait PlatformChanges {
    fn add_membership(&self, school: &SchoolId, subject: &SubjectId) -> Result<()>;
    fn watermark(&self, school: &SchoolId) -> Result<u64>;
    fn advance_watermark(&self, school: &SchoolId, through: u64) -> Result<()>;
    fn update_delivery(&self, d: &delivery::Delivery) -> Result<()>;
    fn active_day(&self, school: &SchoolId, day: chrono::NaiveDate) -> Result<()>;
    fn failed(&self, school: &SchoolId, f: &Fault, at: Instant) -> Result<()>;
    fn resolved(&self, school: &SchoolId, id: &str) -> Result<()>;
    fn pending_retry(&self) -> Result<Option<Ticket>>;
    fn complete_retry(&self, ticket: &Ticket, accepted: bool, now: Instant) -> Result<()>;
}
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
pub fn retry(
    repo: &(impl SchoolChanges + Documents + Grading),
    ticket: &Ticket,
    now: Instant,
) -> Result<bool> {
    let school = repo.school_info()?;
    if ticket.school != school.id {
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
                match crate::documents::restart(repo, &mut packet, now) {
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
pub trait LanguageStore {
    fn save_language(&self, change: &LanguageChange) -> Result<()>;
}
pub trait LanguageQueue: LanguageStore {
    fn pending_language(&self) -> Result<Option<(SchoolId, LanguageChange)>>;
    fn acknowledged_language(&self, school: &SchoolId, change: &LanguageChange) -> Result<()>;
}
pub fn language(
    repo: &impl LanguageStore,
    subject: &SubjectId,
    change: LanguageChange,
) -> Result<()> {
    if subject != &change.account_id || !(1..=9_007_199_254_740_991).contains(&change.version) {
        return Err(Error::Forbidden);
    }
    repo.save_language(&change)
}
