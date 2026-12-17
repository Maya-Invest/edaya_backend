use super::*;
use app::views::{self, FamilyView::*};

pub(super) fn handle(
    repo: &impl Finance,
    s: &Session,
    key: &str,
    q: Value,
    at: Instant,
) -> Result<Value> {
    let view = match key {
        "fees/summary" => Summary,
        "payment" => Payment,
        "settlements" => Settlements,
        _ => return Err(Error::Missing),
    };
    views::family(repo, s, view, body(q)?, at)
}
