//! Authorized ledger read models. The same projections are available to
//! interactive clients, exports and direct callers.
use super::*;
use crate::services::finance as app;
use crate::{domain::documents::iso, services::Session};
use serde_json::{Value, json};

mod accounts;
mod family;
mod reports;
pub use family::{FamilyView, family};
pub use reports::{ReportView, report};

fn render(value: impl serde::Serialize) -> Result<Value> {
    serde_json::to_value(value).map_err(|_| Error::Storage)
}

fn present(mut v: Value) -> Value {
    if let Some(obj) = v.as_object_mut() {
        obj.retain(|_, item| !item.is_null())
    }
    v
}

pub enum AccountView {
    Summary(Scope),
    Statement(Scope),
    Ledger(String),
    Settlements(String),
    Reconcile(String),
    Related(YearId),
}
pub fn account(repo: &impl Finance, a: &Actor, view: AccountView, at: Instant) -> Result<Value> {
    match view {
        AccountView::Summary(q) => {
            accounts::summary(&app::statement(repo, a, q, false)?, false, at)
        }
        AccountView::Statement(q) => {
            accounts::statement(&app::statement(repo, a, q, false)?, false)
        }
        AccountView::Ledger(ref id) | AccountView::Settlements(ref id) => accounts::statement(
            &app::account(repo, a, id, false)?,
            matches!(view, AccountView::Settlements(_)),
        ),
        AccountView::Reconcile(id) => accounts::reconcile(&app::account(repo, a, &id, true)?),
        AccountView::Related(year) => {
            let students = app::related(repo, a, year.clone())?
                .iter()
                .map(|v| accounts::summary(v, false, at))
                .collect::<Result<Vec<_>>>()?;
            Ok(json!({"academicYearId":year,"students":students}))
        }
    }
}
