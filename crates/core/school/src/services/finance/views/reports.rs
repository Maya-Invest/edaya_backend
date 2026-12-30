use super::*;
use crate::ports::finance::PaymentRow;

fn billing(
    c: &Charge,
    name: &str,
    class: Option<&ClassId>,
    account: Option<&Account>,
    service: Option<&String>,
    at: Instant,
) -> Result<Value> {
    let mut v = render(c)?;
    v["studentName"] = json!(name);
    v["classId"] = json!(class);
    v["accountId"] = json!(account.map(|a| &a.id));
    v["availableCredit"] = json!(account.map_or(0, |a| a.available_balance));
    v["catalogServiceId"] = json!(service);
    v["netAmount"] = json!(c.net());
    v["remaining"] = json!(c.remaining());
    v["overdue"] = json!(c.overdue(at).min(c.remaining()));
    for key in [
        "waivedAt",
        "waivedById",
        "waiverReason",
        "cancelledAt",
        "cancelledById",
        "cancellationReason",
        "adjustedAt",
        "adjustedById",
        "adjustmentReason",
        "updatedAt",
        "dueDate",
    ] {
        if v.get(key).is_none() {
            v[key] = Value::Null
        }
    }
    Ok(v)
}

fn receipt(row: PaymentRow) -> Result<Value> {
    let mut v = render(row.payment)?;
    v["studentId"] = json!(row.student);
    v["studentName"] = json!(row.name);
    v["classId"] = json!(row.class);
    v["hasActiveAllocations"] = json!(!Allocation::active(&row.allocations).is_empty());
    for key in [
        "notes",
        "reference",
        "reversedAt",
        "reversedById",
        "reversesPaymentId",
        "reversedByPaymentId",
    ] {
        if v.get(key).is_none() {
            v[key] = Value::Null
        }
    }
    Ok(v)
}

fn matches(v: &Value, q: &Filter) -> bool {
    if q.student_id
        .as_ref()
        .is_some_and(|id| v["studentId"] != id.as_str())
        || q.class_group_id
            .as_ref()
            .is_some_and(|id| v["classId"] != id.as_str())
        || q.status.as_ref().is_some_and(|s| v["status"] != s.as_str())
    {
        return false;
    }
    if let Some(search) = &q.search {
        let search = search.trim().to_lowercase();
        if !["studentName", "label"].iter().any(|key| {
            v[*key]
                .as_str()
                .is_some_and(|s| s.to_lowercase().contains(&search))
        }) {
            return false;
        }
    }
    let date = v["dueDate"].as_str().and_then(|v| v.get(..10));
    q.fee_id
        .as_ref()
        .is_none_or(|id| v["catalogServiceId"] == id.as_str())
        && q.due_from
            .as_deref()
            .is_none_or(|start| date.is_some_and(|d| d >= start))
        && q.due_to
            .as_deref()
            .is_none_or(|end| date.is_some_and(|d| d <= end))
        && match q.due.as_deref() {
            Some("overdue") => v["overdue"].as_i64().unwrap_or(0) > 0,
            Some("outstanding") => v["remaining"].as_i64().unwrap_or(0) > 0,
            _ => true,
        }
}

fn detail(r: &app::Report, q: &Filter, at: Instant) -> Result<Value> {
    q.page_limit()?;
    let id = q
        .charge_id
        .as_ref()
        .ok_or(Error::Invalid("Missing charge ID"))?;
    let Some(c) = r.books.charges.iter().find(|c| &c.id == id) else {
        return Ok(Value::Null);
    };
    let person = r.people.get(&c.student_id).ok_or(Error::Storage)?;
    let account = r.books.accounts.iter().find(|a| a.accepts(c));
    let row = billing(
        c,
        &person.name,
        person.class.as_ref(),
        account,
        r.services.get(&c.enrollment_id),
        at,
    )?;
    Ok(if matches(&row, q) { row } else { Value::Null })
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ReportView {
    Reconcile,
    Aging,
    OpenCharges,
    Overview,
    FeeOverview,
    BillingDetail,
    BillingPage,
    Payments,
}

pub fn report(
    repo: &impl Finance,
    s: &Session,
    view: ReportView,
    q: Filter,
    at: Instant,
) -> Result<Value> {
    use ReportView::*;
    if matches!(view, BillingPage | Payments) {
        let scope = app::page_scope(repo, &s.actor, &q)?;
        q.page_limit()?;
        if view == Payments {
            let page = repo.payment_page(&scope, &q)?;
            let rows = page
                .rows
                .into_iter()
                .map(receipt)
                .collect::<Result<Vec<_>>>()?;
            return Ok(json!({"total":page.total,"rows":rows}));
        }
        let page = repo.billing_page(&scope, &q, at)?;
        let rows = page
            .rows
            .into_iter()
            .map(|row| {
                let account = row.account.as_ref().filter(|a| a.accepts(&row.charge));
                billing(
                    &row.charge,
                    &row.name,
                    row.class.as_ref(),
                    account,
                    row.service.as_ref(),
                    at,
                )
            })
            .collect::<Result<Vec<_>>>()?;
        return Ok(json!({"total":page.total,"rows":rows}));
    }
    let purpose = match view {
        Reconcile => Purpose::Reconcile,
        Aging | OpenCharges => Purpose::Aging,
        Overview | FeeOverview => Purpose::Summary,
        BillingDetail | BillingPage | Payments => Purpose::Pages,
    };
    let r = app::report(repo, &s.actor, &q, purpose)?;
    let b = &r.books;
    let mut v = present(json!({"schoolId":q.school_id,"academicYearId":q.academic_year_id}));
    match purpose {
        Purpose::Reconcile => {
            let (accounts, charges, balanced) = accounts::checks(b, true)?;
            v["accounts"] = Value::Array(accounts);
            v["charges"] = Value::Array(charges);
            v["balanced"] = json!(balanced);
        }
        Purpose::Pages => {
            return detail(&r, &q, at);
        }
        Purpose::Summary => {
            let fee = q.fee_id.as_ref();
            if view == FeeOverview && fee.is_none() {
                return Err(Error::Invalid("Missing fee ID"));
            }
            let totals = Totals::for_charges(
                b.charges
                    .iter()
                    .filter(|c| fee.is_none_or(|id| r.services.get(&c.enrollment_id) == Some(id))),
                at,
            )?;
            let (received, refunded, credit) = if fee.is_some() {
                (0, 0, 0)
            } else {
                (
                    b.receipts("receipt")?,
                    b.receipts("disbursement")?,
                    sum(b.accounts.iter().map(|a| a.available_balance))?,
                )
            };
            return Ok(
                json!({"schoolId":q.school_id,"academicYearId":q.academic_year_id,"currency":r.currency,"scope":"authorized","received":received,"refunded":refunded,
                "netCollected":received-refunded,"availableCredit":credit,"outstanding":totals.outstanding,"overdue":totals.overdue,"overdueStudents":totals.late,
                "studentsAssigned":totals.assigned,"netBilled":totals.net,"applied":totals.applied}),
            );
        }
        Purpose::Aging => {
            let aging = view == Aging;
            let charges=b.charges.iter().filter(|c|c.remaining()>0&&(!aging||c.overdue(at)>0)).map(|c|{
                let mut row=present(json!({"chargeId":c.id,"studentId":c.student_id,"label":c.label,"remainingAmount":c.remaining(),"overdueAmount":c.overdue(at),"dueDate":c.due_date.map(iso)}));
                if !aging{row["status"]=json!(c.status)}
                row
            }).collect::<Vec<_>>();
            if aging {
                let totals = Totals::for_charges(b.charges.iter(), at)?;
                v["currency"] = json!(r.currency);
                v["overdueCount"] = json!(charges.len());
                v["overdueAmount"] = json!(totals.overdue);
                v["outstandingAmount"] = json!(totals.outstanding);
            }
            v["charges"] = Value::Array(charges)
        }
    }
    Ok(v)
}
