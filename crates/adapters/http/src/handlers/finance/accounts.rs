use super::*;
use app::views::{self, AccountView::*};

pub(super) fn handle(
    repo: &impl Finance,
    s: &Session,
    key: &str,
    q: Value,
    at: Instant,
) -> Result<Value> {
    let view = match key {
        "get-student-finance-summary" => Summary(body(q)?),
        "get-student-account-statement" => Statement(body(q)?),
        "get-payment-settlement-history" => Settlements(required(&q, "accountId")?.into()),
        "get-account-statement" => Ledger(required(&q, "accountId")?.into()),
        "reconcile-student-year-account" => Reconcile(required(&q, "accountId")?.into()),
        "get-related-family-finance-overview" => {
            Related(YearId::new(required(&q, "academicYearId")?)?)
        }
        _ => return Err(Error::Missing),
    };
    views::account(repo, &s.actor, view, at)
}
