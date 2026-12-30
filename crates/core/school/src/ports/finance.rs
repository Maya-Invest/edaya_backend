//! Billing, payments, agreements and the student ledger.
use crate::domain::{
    finance::{Enroll, *},
    *,
};
use crate::ports::{people::Registry, read_models::YearScopes};

#[derive(Clone, Copy)]
pub enum Command<'a> {
    Service(Action, &'a ServiceEdit),
    Enroll(&'a Enroll),
    Withdraw(&'a Withdraw),
    Reduction(Change, &'a Reduction),
    Payment(bool, &'a Record),
    Apply(&'a Apply),
    Reverse(&'a ReversePayment),
    Release(&'a ReverseAllocation),
    Retry(&'a Retry),
}

pub struct Books {
    pub accounts: Vec<Account>,
    pub payments: Vec<Payment>,
    pub entries: Vec<Entry>,
    pub allocations: Vec<Allocation>,
    pub charges: Vec<Charge>,
}

pub trait Finance: Registry {
    fn service(&self, id: &str) -> Result<Option<Service>>;
    fn catalog(&self, years: &[YearId]) -> Result<Vec<Service>>;
    fn save_service(&self, v: &Service) -> Result<()>;
    fn subscription(&self, id: &str) -> Result<Option<Subscription>>;
    fn assignments_for_fee(&self, fee: &str, student: &StudentId) -> Result<Vec<Subscription>>;
    fn subscriptions(&self, scope: &YearScopes) -> Result<Vec<Subscription>>;
    fn save_subscription(&self, v: &Subscription) -> Result<()>;
    fn charge(&self, id: &str) -> Result<Option<Charge>>;
    fn save_charge(&self, v: &Charge) -> Result<()>;
    fn charges(&self, scope: &YearScopes) -> Result<Vec<Charge>>;
    fn ledger(&self, scope: &YearScopes) -> Result<Books>;
    fn visible_account(&self, scope: &YearScopes, id: &str) -> Result<Option<Account>>;
    fn visible_payment(&self, scope: &YearScopes, id: &str) -> Result<Option<Payment>>;
    fn account(&self, id: &str) -> Result<Option<Account>>;
    fn save_account(&self, v: &Account) -> Result<()>;
    fn payment(&self, id: &str) -> Result<Option<Payment>>;
    fn has_reference(&self, year: &YearId, reference: &str, id: &str) -> Result<bool>;
    fn save_payment(&self, v: &Payment) -> Result<()>;
    fn append_entry(&self, e: &Entry) -> Result<()>;
    fn allocation(&self, id: &str) -> Result<Option<Allocation>>;
    fn reversal(&self, id: &str) -> Result<Option<Allocation>>;
    fn append_allocation(&self, row: &Allocation) -> Result<()>;
    fn prior_finance(&self, p: &Profile, cmd: Command<'_>) -> Result<Option<Outcome>>;
    fn commit_finance(
        &self,
        p: &Profile,
        cmd: Command<'_>,
        outcome: &Outcome,
        id: &str,
        at: Instant,
    ) -> Result<()>;
    fn automatic_id(&self, fee: &Service, student: &StudentId) -> Result<String>;
    fn fee_revision(&self, service: &Service) -> Result<String>;
    fn fee_runs(&self, id: &str) -> Result<Vec<Run>>;
    fn run_by_id(&self, id: &str) -> Result<Option<Run>>;
    fn next_run(&self) -> Result<Option<Run>>;
    fn save_run(&self, row: &Run) -> Result<()>;
    fn billing_students(&self, r: &Run) -> Result<Vec<(StudentId, GradeId, Option<String>)>>;
    fn status_options(&self) -> Result<Vec<StatusOption>>;
}
