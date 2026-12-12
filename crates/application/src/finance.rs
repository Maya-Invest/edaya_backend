//! Commands for one school's service catalog and student-year ledger.
//! The repository and replay journal participate in the same transaction.
use crate::{people::Registry, records::YearScopes};
use edaya_authorization::Actor;
use edaya_domain::{
    finance::{Enroll, Scope, *},
    *,
};
mod billing;
mod payments;
mod reads;
pub use billing::*;
pub use payments::*;
pub use reads::*;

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
const RECORD: &str = "PAYMENT_RECORD";
const CANCEL: &str = "PAYMENT_CANCEL";
const ALLOCATE: &str = "PAYMENT_ALLOCATE";
const REVERSE: &str = "PAYMENT_REVERSE";
const READ: &str = "PAYMENT_READ";
const MANAGE: &str = "FINANCIAL_CATALOG_MANAGE";
fn currency(repo: &impl Finance) -> Result<String> {
    repo.school_info()?
        .finance_currency
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            fail(
                "SCHOOL_CURRENCY_REQUIRED",
                "Configure the school currency before using finance",
            )
        })
}
pub(crate) fn agreement(expected: &str, actual: &str) -> Result<()> {
    if expected != actual {
        return Err(fail(
            "CURRENCY_MISMATCH",
            "Financial records must use the configured school currency",
        ));
    }
    Ok(())
}
use crate::people::require_student_in_year as access;
fn finish(repo: &impl Finance, a: &Actor, cmd: Command<'_>, id: &str, at: Instant) -> Result<()> {
    repo.commit_finance(a.profile(), cmd, &Outcome::Id(id.into()), id, at)
}
fn get(repo: &impl Finance, id: &str) -> Result<Service> {
    repo.service(id)?.ok_or(Error::Forbidden)
}
fn subscription(repo: &impl Finance, id: &str) -> Result<Subscription> {
    repo.subscription(id)?.ok_or(Error::Forbidden)
}
fn charge(repo: &impl Finance, id: &str) -> Result<Charge> {
    repo.charge(id)?.ok_or(Error::Forbidden)
}
fn required_request(q: &str) -> Result<()> {
    if clean(q)?.encode_utf16().count() > 200 {
        return Err(Error::Invalid("Invalid request identifier"));
    }
    Ok(())
}
pub fn edit(
    repo: &impl Finance,
    a: &Actor,
    verb: Action,
    q: ServiceEdit,
    at: Instant,
) -> Result<Service> {
    a.require_staff(&a.profile().school_id)?;
    if !a.school_grant(MANAGE) {
        return Err(Error::Forbidden);
    }
    if verb != Action::Create {
        required_request(q.request_id.as_deref().unwrap_or_default())?
    }
    let cmd = Command::Service(verb, &q);
    let mut row = if verb == Action::Create {
        Service::create(a.profile().school_id.clone(), &q, at)?
    } else {
        get(repo, &q.id)?
    };
    if !repo.has_year(&row.academic_year_id)? {
        return Err(Error::Forbidden);
    }
    if (q.auto_billing.is_some() || row.auto_billing != Automatic::Off)
        && !a.auto_billing(Some(&row.academic_year_id))
    {
        return Err(Error::Forbidden);
    }
    if let Some(Outcome::Id(id)) = repo.prior_finance(a.profile(), cmd)? {
        return get(repo, &id);
    }
    if verb == Action::Create {
        if repo.service(&row.id)?.is_some() {
            return Err(fail(
                "COMMAND_REPLAY_CONFLICT",
                "Catalog service already exists",
            ));
        }
    } else {
        row.change(verb, &q, at)?
    }
    agreement(&currency(repo)?, &row.currency)?;
    billing::validate(repo, &row)?;
    repo.save_service(&row)?;
    billing::schedule(repo, &row, &a.profile().actor_id, "fee_saved", None, at)?;
    finish(repo, a, cmd, &row.id, at)?;
    Ok(row)
}
pub fn enroll(repo: &impl Finance, a: &Actor, q: Enroll, at: Instant) -> Result<Vec<Subscription>> {
    if !(1..=100).contains(&q.student_ids.len()) {
        return Err(fail(
            "ENROLLMENT_BATCH_LIMIT",
            "Enrollment batch must contain 1–100 students",
        ));
    }
    let fee = get(repo, &q.catalog_service_id)?;
    if fee.status != "active" {
        return Err(fail(
            "CATALOG_INACTIVE",
            format!("Catalog service {} is not active", fee.id),
        ));
    }
    agreement(&currency(repo)?, &fee.currency)?;
    let mut unique = q.student_ids.clone();
    unique.sort_by(|a, b| a.as_str().cmp(b.as_str()));
    unique.dedup();
    for s in &unique {
        access(repo, a, RECORD, s, &fee.academic_year_id)?
    }
    let cmd = Command::Enroll(&q);
    if let Some(Outcome::Ids(ids)) = repo.prior_finance(a.profile(), cmd)? {
        return ids.iter().map(|id| subscription(repo, id)).collect();
    }
    let mut result = Vec::new();
    let mut ids = Vec::new();
    let key = clean(&q.id)?;
    for s in &unique {
        let id = if unique.len() == 1 {
            key.clone()
        } else {
            format!("{key}:{s}")
        };
        if repo.subscription(&id)?.is_some() {
            return Err(fail(
                "COMMAND_REPLAY_CONFLICT",
                "Service enrollment already exists",
            ));
        }
        if repo
            .assignments_for_fee(&fee.id, s)?
            .iter()
            .any(|v| v.status == "active")
        {
            return Err(fail(
                "ENROLLMENT_ACTIVE_EXISTS",
                format!("Student {s} is already enrolled in {}", fee.id),
            ));
        }
        let row = fee.enroll(id.clone(), s.clone(), q.price_override, None, at)?;
        repo.save_subscription(&row)?;
        repo.save_charge(&row.charge(q.due_date, at)?)?;
        ids.push(id);
        result.push(row);
    }
    repo.commit_finance(a.profile(), cmd, &Outcome::Ids(ids), &q.id, at)?;
    Ok(result)
}
pub fn materialize(repo: &impl Finance, a: &Actor, id: &str, at: Instant) -> Result<Charge> {
    let row = subscription(repo, id)?;
    access(repo, a, RECORD, &row.student_id, &row.academic_year_id)?;
    if let Some(c) = repo.charge(id)? {
        return Ok(c);
    }
    let c = row.charge(None, at)?;
    repo.save_charge(&c)?;
    Ok(c)
}
pub fn withdraw(repo: &impl Finance, a: &Actor, q: Withdraw, at: Instant) -> Result<Subscription> {
    let mut row = subscription(repo, &q.enrollment_id)?;
    access(repo, a, CANCEL, &row.student_id, &row.academic_year_id)?;
    let cmd = Command::Withdraw(&q);
    if repo.prior_finance(a.profile(), cmd)?.is_none() {
        if row.status == "active" {
            if repo
                .charge(&row.id)?
                .is_some_and(|c| c.cancelled_at.is_none())
            {
                return Err(fail(
                    "ENROLLMENT_HAS_CHARGE",
                    format!("Enrollment {} still has an active charge", row.id),
                ));
            }
            row.status = "cancelled".into();
            row.cancellation_reason = Some(clean(&q.reason)?);
            row.cancelled_at = Some(at);
            row.cancelled_by_id = Some(a.profile().actor_id.clone());
            row.updated_at = Some(at);
            repo.save_subscription(&row)?;
        }
        finish(repo, a, cmd, &row.id, at)?;
    }
    Ok(row)
}
pub fn reduce(
    repo: &impl Finance,
    a: &Actor,
    verb: Change,
    q: Reduction,
    at: Instant,
) -> Result<Charge> {
    let mut c = charge(repo, &q.charge_id)?;
    required_request(&q.request_id)?;
    access(repo, a, RECORD, &c.student_id, &c.academic_year_id)?;
    if verb == Change::Cancel {
        access(repo, a, CANCEL, &c.student_id, &c.academic_year_id)?
    }
    let cmd = Command::Reduction(verb, &q);
    if repo.prior_finance(a.profile(), cmd)?.is_none() {
        c.reduce(verb, &q, &a.profile().actor_id, at)?;
        repo.save_charge(&c)?;
        finish(repo, a, cmd, &c.id, at)?;
    }
    Ok(c)
}
