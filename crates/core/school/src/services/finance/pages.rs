//! Authorize the visible ledger before selecting a page. Only selected rows
//! need the charge and settlement rules used in the result.
use super::*;
use crate::ports::finance::{BillingRow, Page};

pub struct BillingItem {
    pub charge: Charge,
    pub name: String,
    pub class: Option<ClassId>,
    pub service: Option<String>,
    pub account_id: Option<String>,
    pub available_credit: i64,
    pub net_amount: i64,
    pub remaining: i64,
    pub overdue: i64,
}

impl BillingItem {
    fn from_row(row: BillingRow, at: Instant) -> Self {
        let account = row.account.filter(|a| a.accepts(&row.charge));
        let remaining = row.charge.remaining();
        Self {
            name: row.name,
            class: row.class,
            service: row.service,
            available_credit: account.as_ref().map_or(0, |a| a.available_balance),
            account_id: account.map(|a| a.id),
            net_amount: row.charge.net(),
            remaining,
            overdue: row.charge.overdue(at).min(remaining),
            charge: row.charge,
        }
    }
}

pub fn billing_page(
    repo: &impl Finance,
    actor: &Actor,
    q: &Filter,
    at: Instant,
) -> Result<Page<BillingItem>> {
    let scope = page_scope(repo, actor, q)?;
    let page = repo.billing_page(&scope, q, at)?;
    Ok(Page {
        total: page.total,
        rows: page
            .rows
            .into_iter()
            .map(|row| BillingItem::from_row(row, at))
            .collect(),
    })
}

pub fn billing_detail(
    repo: &impl Finance,
    actor: &Actor,
    mut q: Filter,
    at: Instant,
) -> Result<Option<BillingItem>> {
    let scope = page_scope(repo, actor, &q)?;
    if q.charge_id.is_none() {
        return Err(Error::Invalid("Missing charge ID"));
    }
    // A detail request validates the page arguments but selects the charge
    // by ID and filters, independently of the caller's current offset.
    q.offset = None;
    q.limit = Some(1);
    let page = repo.billing_page(&scope, &q, at)?;
    Ok(page
        .rows
        .into_iter()
        .next()
        .map(|row| BillingItem::from_row(row, at)))
}

pub struct PaymentItem {
    pub payment: Payment,
    pub student: StudentId,
    pub name: String,
    pub class: Option<ClassId>,
    pub has_active_allocations: bool,
}

pub fn payment_page(repo: &impl Finance, actor: &Actor, q: &Filter) -> Result<Page<PaymentItem>> {
    let scope = page_scope(repo, actor, q)?;
    let page = repo.payment_page(&scope, q)?;
    Ok(Page {
        total: page.total,
        rows: page
            .rows
            .into_iter()
            .map(|row| PaymentItem {
                payment: row.payment,
                student: row.student,
                name: row.name,
                class: row.class,
                has_active_allocations: !Allocation::active(&row.allocations).is_empty(),
            })
            .collect(),
    })
}
