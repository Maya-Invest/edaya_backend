use super::*;
use app::views::{self, ReportView::*};
use edaya_school::{domain::documents::iso, ports::finance::Page};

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
        "get-finance-billing-detail" => {
            let item = app::billing_detail(repo, &s.actor, body(q)?, at)?;
            return Ok(item.map_or(Value::Null, billing));
        }
        "get-finance-billing-page" => {
            return Ok(page(
                app::billing_page(repo, &s.actor, &body(q)?, at)?,
                billing,
            ));
        }
        "get-finance-payments-page" => {
            return Ok(page(app::payment_page(repo, &s.actor, &body(q)?)?, payment));
        }
        _ => return Err(Error::Missing),
    };
    views::report(repo, s, view, body(q)?, at)
}

fn page<T>(page: Page<T>, project: fn(T) -> Value) -> Value {
    let mut result = json!({"total": page.total});
    result["rows"] = Value::Array(page.rows.into_iter().map(project).collect());
    result
}

fn billing(item: app::BillingItem) -> Value {
    let c = item.charge;
    let installments = c
        .installments
        .into_iter()
        .map(|part| {
            let mut row = json!({
                "id": part.id, "label": part.label, "expectedAmount": part.expected_amount,
            });
            // Unlike the charge's date, an absent installment date is omitted.
            if let Some(date) = part.due_date {
                row["dueDate"] = json!(iso(date));
            }
            row
        })
        .collect::<Vec<_>>();
    json!({
        "id": c.id, "schoolId": c.school_id, "academicYearId": c.academic_year_id,
        "studentId": c.student_id, "studentName": item.name, "classId": item.class,
        "enrollmentId": c.enrollment_id, "catalogServiceId": item.service,
        "accountId": item.account_id, "availableCredit": item.available_credit,
        "label": c.label, "status": c.status, "currency": c.currency,
        "expectedAmount": c.expected_amount, "allocatedAmount": c.allocated_amount,
        "netAmount": item.net_amount, "remaining": item.remaining, "overdue": item.overdue,
        "adjustmentAmount": c.adjustment_amount, "adjustmentReason": c.adjustment_reason,
        "adjustedById": c.adjusted_by_id, "adjustedAt": c.adjusted_at.map(iso),
        "waiverAmount": c.waiver_amount, "waiverReason": c.waiver_reason,
        "waivedById": c.waived_by_id, "waivedAt": c.waived_at.map(iso),
        "cancellationReason": c.cancellation_reason, "cancelledById": c.cancelled_by_id,
        "cancelledAt": c.cancelled_at.map(iso), "dueDate": c.due_date.map(iso),
        "installments": installments, "createdAt": iso(c.created_at), "updatedAt": c.updated_at.map(iso),
    })
}

fn payment(item: app::PaymentItem) -> Value {
    let p = item.payment;
    json!({
        "id": p.id, "schoolId": p.school_id, "academicYearId": p.academic_year_id,
        "studentId": item.student, "studentName": item.name, "classId": item.class,
        "accountId": p.account_id, "kind": p.kind, "amount": p.amount, "currency": p.currency,
        "paymentDate": iso(p.payment_date), "method": p.method, "status": p.status,
        "reference": p.reference, "notes": p.notes, "recordedById": p.recorded_by_id,
        "reversedAt": p.reversed_at.map(iso), "reversedById": p.reversed_by_id,
        "reversesPaymentId": null, "reversedByPaymentId": null,
        "createdAt": iso(p.created_at), "hasActiveAllocations": item.has_active_allocations,
    })
}
