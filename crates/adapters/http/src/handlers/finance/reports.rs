use super::*;
use app::views::{self, ReportView::*};

pub(super) fn handle(
    repo: &impl Finance,
    s: &Session,
    key: &str,
    q: Value,
    at: Instant,
) -> Result<Value> {
    let view = match key {
        "get-finance-reconciliation" | "reconcile-school-finance" => Reconcile,
        "get-school-finance-aging" => Aging,
        "list-open-due-charges" => OpenCharges,
        "get-finance-overview" => Overview,
        "get-fee-finance-overview" => FeeOverview,
        "get-finance-billing-detail" => BillingDetail,
        "get-finance-billing-page" => BillingPage,
        "get-finance-payments-page" => Payments,
        _ => return Err(Error::Missing),
    };
    views::report(repo, s, view, body(q)?, at)
}
