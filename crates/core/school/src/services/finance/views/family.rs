use super::*;
use crate::domain::{SchoolId, StudentId};
use serde::Deserialize;
use std::cmp::Reverse;

fn micros(at: Instant) -> String {
    at.to_rfc3339_opts(chrono::SecondsFormat::Micros, true)
}

fn payment(b: &Books, p: &Payment, detail: bool) -> Value {
    json!({"id":p.id,"kind":p.kind,"amount":p.amount,"currency":p.currency,"method":p.method,"status":p.status,
        "paymentDate":if detail{iso(p.payment_date)}else{micros(p.payment_date)},"reference":p.reference,"chargeLabels":b.labels(p)})
}

#[derive(Deserialize)]
struct Boundary(
    SchoolId,
    StudentId,
    YearId,
    Option<String>,
    String,
    Option<Instant>,
    String,
    String,
);
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FamilyView {
    Summary,
    Payment,
    Settlements,
}

pub fn family(
    repo: &impl Finance,
    s: &Session,
    view: FamilyView,
    q: FamilyPage,
    at: Instant,
) -> Result<Value> {
    let summary = app::statement(
        repo,
        &s.actor,
        Scope {
            student_id: q.student_id,
            academic_year_id: q.academic_year_id,
            currency: None,
        },
        true,
    )?;
    let b = &summary.books;
    if view == FamilyView::Summary {
        return accounts::summary(&summary, true, at);
    }
    if view == FamilyView::Payment {
        let id = q.payment_id.ok_or(Error::Invalid("Missing payment"))?;
        let row = b
            .payments
            .iter()
            .find(|p| p.id == id)
            .map(|p| payment(b, p, true));
        return Ok(json!({"payment":row}));
    }
    let school = &s.actor.profile().school_id;
    let account = b.accounts.first().map(|v| &v.id);
    let limit = q.limit.unwrap_or(30);
    if !(1..=100).contains(&limit) {
        return Err(Error::Invalid("Invalid limit"));
    }
    let mut payments = b.payments.iter().collect::<Vec<_>>();
    let mut charges = b
        .charges
        .iter()
        .filter(|c| c.cancelled_at.is_none())
        .collect::<Vec<_>>();
    payments.sort_by_key(|v| (Reverse(v.payment_date), &v.id));
    charges.sort_by_key(|c| {
        (
            c.due_date.unwrap_or(Instant::MAX_UTC),
            c.due_date.is_none().then_some(&c.label),
            &c.id,
        )
    });
    if let Some(raw) = q.cursor {
        let invalid = || Error::Invalid("Invalid settlement history cursor");
        let Boundary(tenant, child, year, owner, section, date, label, id) =
            serde_json::from_str(&raw).map_err(|_| invalid())?;
        if &tenant != school
            || child != summary.student
            || year != summary.year
            || owner.as_ref() != account
            || id.is_empty()
        {
            return Err(invalid());
        }
        match section.as_str() {
            "payments" => {
                charges.clear();
                let when = date.ok_or_else(invalid)?;
                payments.retain(|p| (Reverse(p.payment_date), &p.id) > (Reverse(when), &id));
            }
            "charges" => {
                payments.clear();
                charges.retain(|c| match date {
                    Some(d) => c.due_date.is_none_or(|dt| (dt, &c.id) > (d, &id)),
                    None => c.due_date.is_none() && (&c.label, &c.id) > (&label, &id),
                })
            }
            _ => return Err(invalid()),
        }
    }
    let next_payment = (payments.len() > limit).then(|| {
        let p = payments[limit - 1];
        json!([
            school,
            summary.student,
            summary.year,
            account,
            "payments",
            micros(p.payment_date),
            "",
            p.id
        ])
        .to_string()
    });
    let next_charge = (charges.len() > limit).then(|| {
        let c = charges[limit - 1];
        json!([
            school,
            summary.student,
            summary.year,
            account,
            "charges",
            c.due_date.map(micros),
            if c.due_date.is_none() {
                c.label.as_str()
            } else {
                ""
            },
            c.id
        ])
        .to_string()
    });
    let payments = payments
        .into_iter()
        .take(limit)
        .map(|p| payment(b, p, false))
        .collect::<Vec<_>>();
    let charges=charges.into_iter().take(limit).map(|c|{
        let count=b.allocations.iter().filter(|v|v.charge_id==c.id&&v.kind=="settle").count();
        json!({"id":c.id,"label":c.label,"currency":c.currency,"status":c.status,"dueDate":c.due_date.map(micros),
            "expectedAmount":c.expected_amount,"allocatedAmount":c.allocated_amount,"adjustmentAmount":c.adjustment_amount,"waiverAmount":c.waiver_amount,"settlementCount":count})
    }).collect::<Vec<_>>();
    Ok(
        json!({"studentId":summary.student,"academicYearId":summary.year,"accountId":account,"currency":summary.currency,"payments":payments,
        "charges":charges,"nextPaymentCursor":next_payment,"nextChargeCursor":next_charge}),
    )
}
