use crate::domain::{
    Instant, Result, SchoolId, SubjectId,
    projections::{Fault, LanguageChange, Ticket},
};
use edaya_kernel::delivery;
pub use edaya_kernel::projections::LanguageStore;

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

pub trait LanguageQueue: LanguageStore {
    fn pending_language(&self) -> Result<Option<(SchoolId, LanguageChange)>>;
    fn acknowledged_language(&self, school: &SchoolId, change: &LanguageChange) -> Result<()>;
}
