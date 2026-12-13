use crate::domain::{
    Activity, AuditFilter, Conversions, DeliveryCount, Instant, Job, JobsFilter, Operator, Result,
    Usage,
};
use chrono::NaiveDate;
pub use edaya_kernel::delivery::inspection::Audit;

pub trait Monitoring {
    fn audit_delivery(
        &self,
        user: &Operator,
        at: Instant,
        read: Audit<'_>,
        count: usize,
    ) -> Result<()>;
    fn job(&self, id: &str) -> Result<Option<Job>>;
    fn diagnostics(&self, filter: &JobsFilter) -> Result<Vec<Job>>;
    fn activity(&self, filter: &AuditFilter) -> Result<Vec<Activity>>;
    fn usage(&self, today: NaiveDate) -> Result<Usage>;
    fn conversions(&self, from: Instant, to: Instant) -> Result<Conversions>;
    fn suspended(&self) -> Result<u64>;
    fn jobs(&self) -> Result<u64>;
    fn support(&self) -> Result<u64>;
    fn deliveries(&self, from: Instant, to: Instant) -> Result<Vec<(NaiveDate, DeliveryCount)>>;
    fn audit_inspection(
        &self,
        user: &Operator,
        from: Instant,
        to: Instant,
        count: u64,
    ) -> Result<()>;
}
