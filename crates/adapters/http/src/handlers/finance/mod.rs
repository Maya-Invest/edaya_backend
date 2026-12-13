use crate::request::body;
use crate::response::render;
use crate::shared::entities;
use crate::shared::filtering;
use crate::shared::serialization;
use edaya_school::domain::{Error, Instant, Result, YearId};
use edaya_school::domain::{
    documents::iso,
    finance::{Action, Allocation, Change, Charge, Entry, FamilyPage, Filter, Payment, Scope, sum},
};
use edaya_school::{
    ports::finance::{Books, Finance},
    services::{
        Session,
        finance::{self as app, Purpose, Statement, Totals},
    },
};
use serde_json::{Value, json};
mod accounts;
mod family;
mod reports;

pub(crate) fn accepts(method: &str, path: &str) -> bool {
    if path.starts_with("/core/entities/") && matches!(method, "GET" | "POST") {
        return matches!(
            path.split('/').nth(3),
            Some(
                "catalog-services"
                    | "student-service-enrollments"
                    | "student-charges"
                    | "payments"
                    | "student-year-accounts"
            )
        );
    }
    method == "GET"
        && matches!(
            path,
            "/core/guardian/payment" | "/core/guardian/fees/summary" | "/core/guardian/settlements"
        )
        || method == "POST"
            && matches!(
                path,
                "/core/commands/record-payment"
                    | "/core/commands/reverse-payment"
                    | "/core/commands/get-auto-billing-options"
                    | "/core/commands/get-fee-auto-billing"
                    | "/core/commands/retry-auto-billing"
                    | "/core/commands/create-catalog-service"
                    | "/core/commands/update-catalog-service"
                    | "/core/commands/activate-catalog-service"
                    | "/core/commands/archive-catalog-service"
                    | "/core/commands/enroll-student-in-service"
                    | "/core/commands/enroll-students-in-service"
                    | "/core/commands/cancel-service-enrollment"
                    | "/core/commands/materialize-one-time-charge"
                    | "/core/commands/adjust-student-charge"
                    | "/core/commands/waive-student-charge"
                    | "/core/commands/cancel-student-charge"
                    | "/core/commands/allocate-account-balance"
                    | "/core/commands/reverse-allocation"
                    | "/core/commands/refund-available-balance"
                    | "/core/queries/get-student-finance-summary"
                    | "/core/queries/get-account-statement"
                    | "/core/queries/get-school-finance-aging"
                    | "/core/queries/get-finance-overview"
                    | "/core/queries/get-fee-finance-overview"
                    | "/core/queries/get-finance-billing-page"
                    | "/core/queries/get-finance-payments-page"
                    | "/core/queries/get-finance-billing-detail"
                    | "/core/queries/get-finance-reconciliation"
                    | "/core/queries/preview-account-allocation"
                    | "/core/queries/get-related-family-finance-overview"
                    | "/core/queries/get-student-account-statement"
                    | "/core/queries/list-open-due-charges"
                    | "/core/queries/get-payment-settlement-history"
                    | "/core/queries/reconcile-student-year-account"
                    | "/core/queries/reconcile-school-finance"
            )
}

fn required<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v[key]
        .as_str()
        .filter(|v| !v.trim().is_empty())
        .ok_or(Error::Invalid("Missing finance identifier"))
}

fn present(mut v: Value) -> Value {
    if let Some(obj) = v.as_object_mut() {
        obj.retain(|_, item| !item.is_null())
    }
    v
}

fn entity(
    repo: &impl Finance,
    s: &Session,
    method: &str,
    path: &str,
    input: Value,
) -> Result<Value> {
    let (name, action) = path.split_once('/').ok_or(Error::Missing)?;
    let a = &s.actor;
    let (rows, fields): (Vec<Value>, &[&str]) = match name {
        "catalog-services" => (
            serialization::rows(app::catalog(repo, a)?)?,
            &[
                "id",
                "schoolId",
                "academicYearId",
                "name",
                "shortName",
                "category",
                "status",
                "currency",
                "defaultPrice",
                "billingKind",
                "createdAt",
                "updatedAt",
            ],
        ),
        "student-service-enrollments" => (
            serialization::rows(app::subscriptions(repo, a)?)?,
            &[
                "id",
                "schoolId",
                "academicYearId",
                "catalogServiceId",
                "studentId",
                "status",
                "source",
                "enrolledAt",
                "cancelledAt",
                "createdAt",
                "updatedAt",
            ],
        ),
        "student-charges" => (
            serialization::rows(app::charges(repo, a)?)?,
            &[
                "id",
                "schoolId",
                "academicYearId",
                "enrollmentId",
                "studentId",
                "label",
                "status",
                "currency",
                "dueDate",
                "createdAt",
                "updatedAt",
                "expectedAmount",
                "allocatedAmount",
                "cancelledAt",
            ],
        ),
        "student-year-accounts" => (
            serialization::rows(app::accounts(repo, a)?)?,
            &[
                "id",
                "schoolId",
                "studentId",
                "academicYearId",
                "currency",
                "availableBalance",
                "createdAt",
                "updatedAt",
            ],
        ),
        "payments" => (
            serialization::rows(app::payments(repo, a)?)?,
            &[
                "id",
                "schoolId",
                "academicYearId",
                "accountId",
                "kind",
                "amount",
                "currency",
                "paymentDate",
                "method",
                "status",
                "reference",
                "recordedById",
                "createdAt",
            ],
        ),
        _ => return Err(Error::Missing),
    };
    filtering::resource(rows, method, action, input, fields)
}

pub(crate) fn handle(
    repo: &impl Finance,
    s: &Session,
    method: &str,
    path: &str,
    mut q: Value,
    at: Instant,
) -> Result<Value> {
    let a = &s.actor;
    if let Some(key) = path.strip_prefix("/core/entities/") {
        return entity(repo, s, method, key, q);
    }
    if let Some(key) = path.strip_prefix("/core/guardian/") {
        if let Some(n) = q["limit"].as_str() {
            q["limit"] = json!(
                n.parse::<usize>()
                    .map_err(|_| Error::Invalid("Invalid limit"))?
            )
        }
        return family::page(repo, s, key, body(q)?, at);
    }
    if let Some(key) = path.strip_prefix("/core/queries/") {
        return match key {
            "preview-account-allocation" => render(app::preview(repo, a, body(q)?)?),
            "get-student-finance-summary" => {
                accounts::summary(&app::statement(repo, a, body(q)?, false)?, false, at)
            }
            "get-student-account-statement" => {
                accounts::statement(&app::statement(repo, a, body(q)?, false)?, false)
            }
            "get-payment-settlement-history" | "get-account-statement" => accounts::statement(
                &app::account(repo, a, required(&q, "accountId")?, false)?,
                key.contains("settlement"),
            ),
            "reconcile-student-year-account" => {
                accounts::reconcile(&app::account(repo, a, required(&q, "accountId")?, true)?)
            }
            "get-related-family-finance-overview" => {
                let year = YearId::new(required(&q, "academicYearId")?)?;
                let students = app::related(repo, a, year.clone())?
                    .iter()
                    .map(|v| accounts::summary(v, false, at))
                    .collect::<Result<Vec<_>>>()?;
                Ok(json!({"academicYearId":year,"students":students}))
            }
            _ => reports::handle(repo, s, key, body(q)?, at),
        };
    }
    let key = path.strip_prefix("/core/commands/").ok_or(Error::Missing)?;
    match key {
        "create-catalog-service"
        | "update-catalog-service"
        | "activate-catalog-service"
        | "archive-catalog-service" => {
            let verb = match key {
                "create-catalog-service" => Action::Create,
                "update-catalog-service" => Action::Edit,
                "activate-catalog-service" => Action::Activate,
                _ => Action::Archive,
            };
            if let Some(terms) = q.get_mut("billingTerms") {
                entities::dated(terms, &["singleDueDate"])?;
                if let Some(rows) = terms["installments"].as_array_mut() {
                    for row in rows {
                        entities::dated(row, &["dueDate"])?
                    }
                }
            }
            render(app::edit(repo, a, verb, body(q)?, at)?)
        }
        "get-auto-billing-options" => {
            let opt = app::options(repo, a)?;
            let grades = opt
                .grades
                .into_iter()
                .map(|g| json!({"id":g.id,"label":g.short_name.unwrap_or(g.name)}))
                .collect::<Vec<_>>();
            Ok(
                json!({"canConfigureAutomatic":opt.automatic,"gradeLevels":grades,"placementStatuses":opt.statuses}),
            )
        }
        "get-fee-auto-billing" => {
            let rows=app::runs(repo,a,required(&q,"catalogServiceId")?)?.into_iter().map(|r|present(json!({"id":r.id,"status":r.status,"createdCount":r.created_count,"skippedCount":r.skipped_count,
                "failureCode":r.failure_code,"createdAt":iso(r.created_at),"updatedAt":iso(r.updated_at)}))).collect::<Vec<_>>();
            Ok(json!({"runs":rows}))
        }
        "retry-auto-billing" => Ok(json!({"id":app::retry(repo,a,body(q)?,at)?})),
        "enroll-student-in-service" | "enroll-students-in-service" => {
            let single = key == "enroll-student-in-service";
            if single {
                q["studentIds"] = json!([required(&q, "studentId")?])
            }
            entities::dated(&mut q, &["dueDate"])?;
            let mut rows = app::enroll(repo, a, body(q)?, at)?;
            if single {
                render(rows.pop().ok_or(Error::Storage)?)
            } else {
                render(rows)
            }
        }
        "cancel-service-enrollment" => render(app::withdraw(repo, a, body(q)?, at)?),
        "materialize-one-time-charge" => render(app::materialize(
            repo,
            a,
            required(&q, "enrollmentId")?,
            at,
        )?),
        "adjust-student-charge" | "waive-student-charge" | "cancel-student-charge" => {
            let verb = match key {
                "adjust-student-charge" => Change::Adjust,
                "waive-student-charge" => Change::Waive,
                _ => Change::Cancel,
            };
            render(app::reduce(repo, a, verb, body(q)?, at)?)
        }
        "record-payment" | "refund-available-balance" => {
            entities::dated(&mut q, &["paymentDate"])?;
            render(app::record(
                repo,
                a,
                key == "refund-available-balance",
                body(q)?,
                at,
            )?)
        }
        "allocate-account-balance" => render(app::allocate(repo, a, body(q)?, at)?),
        "reverse-payment" => render(app::reverse(repo, a, body(q)?, at)?),
        "reverse-allocation" => {
            let r = app::release(repo, a, body(q)?, at)?;
            Ok(
                json!({"id":r.id,"accountId":r.account_id,"chargeId":r.charge_id,"amount":r.amount,"kind":r.kind}),
            )
        }
        _ => Err(Error::Missing),
    }
}
