//! Billing queries retain their public POST command paths.
use super::{Finance, Instant, Result, Value, app, body, json, required};
use edaya_application::school::{Action, Operation};
use edaya_school::domain::{access::authorization::Actor, documents::iso};

pub(crate) enum Route {
    Options,
    Runs,
    Retry,
}

pub(crate) fn route(method: &str, path: &str) -> Option<Route> {
    match (method, path) {
        ("POST", "/core/commands/get-auto-billing-options") => Some(Route::Options),
        ("POST", "/core/commands/get-fee-auto-billing") => Some(Route::Runs),
        ("POST", "/core/commands/retry-auto-billing") => Some(Route::Retry),
        _ => None,
    }
}

impl crate::SchoolRequest {
    /// Reject unauthorized retries before scheduling recovery. The write still
    /// resolves the session and checks the run's year inside its transaction.
    pub fn preflight_billing_retry<R: Finance>(
        &self,
        at: Instant,
        open: impl FnOnce() -> Result<R>,
    ) -> Result<()> {
        if matches!(route(&self.method, &self.path), Some(Route::Retry)) {
            let repo = open()?;
            let session = self.scope(at)?.authorize(&repo)?;
            app::authorized_retry_run(&repo, &session.actor, &body(self.body.clone())?)?;
        }
        Ok(())
    }
}

impl Route {
    pub(crate) fn operation(self) -> Operation {
        let (action, query) = match self {
            Self::Options | Self::Runs => (Action::Other, true),
            Self::Retry => (Action::ChangeBilling, false),
        };
        Operation {
            action,
            public: true,
            query,
        }
    }

    pub(crate) fn handle(
        self,
        repo: &impl Finance,
        actor: &Actor,
        input: Value,
        at: Instant,
    ) -> Result<Value> {
        match self {
            Self::Options => {
                let opt = app::options(repo, actor)?;
                let grades = opt
                    .grades
                    .into_iter()
                    .map(|g| json!({"id":g.id,"label":g.short_name.unwrap_or(g.name)}))
                    .collect::<Vec<_>>();
                Ok(json!({
                    "canConfigureAutomatic":opt.automatic,
                    "gradeLevels":grades,
                    "placementStatuses":opt.statuses,
                }))
            }
            Self::Runs => {
                let rows = app::runs(repo, actor, required(&input, "catalogServiceId")?)?
                    .into_iter()
                    .map(|r| {
                        let mut row = json!({
                            "id":r.id, "status":r.status,
                            "createdCount":r.created_count, "skippedCount":r.skipped_count,
                            "createdAt":iso(r.created_at), "updatedAt":iso(r.updated_at),
                        });
                        if let Some(code) = r.failure_code {
                            row["failureCode"] = json!(code);
                        }
                        row
                    })
                    .collect::<Vec<_>>();
                Ok(json!({"runs":rows}))
            }
            Self::Retry => Ok(json!({"id":app::retry(repo, actor, body(input)?, at)?})),
        }
    }
}
