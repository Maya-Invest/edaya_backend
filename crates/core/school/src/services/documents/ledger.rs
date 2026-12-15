use super::*;
use crate::domain::finance::{Account, Allocation};
use crate::services::finance::{agreement, one};

/// Freeze the balance and application of payments at issue time. A queued renderer
/// must never fetch newer ledger data after a reversal or a change to a charge.
pub(super) fn financial_source(
    repo: &impl Documents,
    school: &School,
    q: &Issue,
    now: Instant,
) -> Result<Source> {
    let key = q.template_key.as_str();
    let payment = if matches!(key, "receipt.v1" | "settlement-quittance.v1") {
        Some(
            repo.payment(&q.source_id)?
                .filter(|p| {
                    p.school_id == school.id && p.kind == "receipt" && p.status == "recorded"
                })
                .ok_or_else(missing)?,
        )
    } else {
        None
    };
    let id = payment.as_ref().map_or(&q.source_id, |p| &p.account_id);
    let currency = school
        .finance_currency
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            conflict(
                "SCHOOL_CURRENCY_REQUIRED",
                "Configure the school currency before issuing financial documents",
            )
        })?;
    let account = match repo.account(id)? {
        Some(a) if a.school_id == school.id => a,
        // A debt can predate the first receipt, which is what persists the
        // account. Resolve only the canonical address for this pupil and year.
        // The open charge and document permission checks still apply below.
        None if matches!(key, "invoice.v1" | "payment-reminder.v1") => {
            let a = Account::open(
                school.id.clone(),
                q.student_id.clone().ok_or_else(missing)?,
                q.academic_year_id.clone().ok_or_else(missing)?,
                currency.into(),
                now,
            );
            if &a.id != id {
                return Err(missing());
            }
            a
        }
        _ => return Err(missing()),
    };
    agreement(currency, &account.currency)?;
    let student = repo
        .registered_student(&account.student_id)?
        .filter(|v| v.school_id == school.id)
        .ok_or_else(missing)?;
    let year = school_year(repo, &account.academic_year_id)?;
    let mut facts = Facts::from_school(school, &year, true);
    facts.student_name = Some(student_name(&student));
    let scope = one(&student.id, &year.id);
    let mut lines = Vec::new();
    let mut keys = Vec::new();
    let version = if let Some(p) = &payment {
        agreement(currency, &p.currency)?;
        if p.academic_year_id != year.id {
            return Err(missing());
        }
        let books = repo.ledger(&scope)?;
        for entry in Allocation::active(&books.allocations)
            .into_iter()
            .filter(|r| {
                r.caused_by_payment_id.as_ref() == Some(&p.id) && r.account_id == account.id
            })
        {
            keys.push(entry.id.clone());
            lines.push(LedgerLine {
                label: entry.charge_id.clone(),
                amount: entry.amount,
                due_day: None,
            });
        }
        if key == "settlement-quittance.v1" && lines.is_empty() {
            return Err(missing());
        }
        keys.sort();
        format!("{}:{}:{}:{}", p.id, p.status, p.amount, keys.join(","))
    } else {
        for c in repo.charges(&scope)? {
            agreement(currency, &c.currency)?;
            keys.push(format!("{}:{}:{}", c.id, c.allocated_amount, c.status));
            let open = c.remaining() > 0 && !matches!(c.status.as_str(), "cancelled" | "waived");
            if key == "invoice.v1" && !open
                || key == "payment-reminder.v1" && (!open || c.overdue(now) == 0)
            {
                continue;
            }
            lines.push(LedgerLine {
                label: c.label.clone(),
                due_day: c.due_date.map(|v| facts.day(v)).transpose()?,
                amount: c.remaining(),
            });
        }
        if key != "account-statement.v1" && lines.is_empty() {
            return Err(missing());
        }
        keys.sort();
        format!("{}:{}", account.id, keys.join("|"))
    };
    facts.finance = Some(LedgerFacts {
        currency: currency.into(),
        at: payment.as_ref().map_or(now, |p| p.payment_date),
        reference: payment.as_ref().and_then(|p| p.reference.clone()),
        payment: payment.map(|p| p.amount),
        available: (key == "account-statement.v1").then_some(account.available_balance),
        lines,
    });
    Ok(Source {
        version,
        student: Some(student),
        class: None,
        year,
        facts,
    })
}
