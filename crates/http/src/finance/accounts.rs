use super::*;
pub(super) fn summary(s: &Statement, family: bool, at: Instant) -> Result<Value> {
    let totals = Totals::for_charges(s.books.charges.iter(), at)?;
    let account = s.books.accounts.first();
    let mut v = json!({"studentId":s.student,"academicYearId":s.year,"accountId":account.map(|a|&a.id),"currency":s.currency,
        "available":account.map_or(0,|a|a.available_balance),"outstanding":totals.outstanding,"overdue":totals.overdue});
    if family {
        v["expected"] = json!(totals.expected);
        v["paid"] = json!(totals.applied);
        v["overdueCount"] = json!(totals.count);
        return Ok(v);
    }
    for field in ["available", "outstanding", "overdue"] {
        v[field] = json!({"amount":v[field],"currency":s.currency})
    }
    Ok(present(v))
}
pub(super) fn statement(s: &Statement, history: bool) -> Result<Value> {
    let b = &s.books;
    let Some(a) = b.accounts.first() else {
        return Ok(Value::Null);
    };
    let payments=b.payments.iter().map(|p|present(json!({"id":p.id,"kind":p.kind,"amount":p.amount,"status":p.status,"paymentDate":iso(p.payment_date),"method":p.method,"reference":p.reference}))).collect::<Vec<_>>();
    let allocations = b
        .allocations
        .iter()
        .map(|r| {
            let mut v = json!({"id":r.id,"chargeId":r.charge_id,"amount":r.amount,"kind":r.kind});
            if history {
                v["causedByPaymentId"] = json!(r.caused_by_payment_id);
                v["reversesAllocationId"] = json!(r.reverses_allocation_id);
                v["recordedAt"] = json!(iso(r.recorded_at));
            }
            present(v)
        })
        .collect::<Vec<_>>();
    let mut v = json!({"accountId":a.id,"studentId":s.student,"academicYearId":s.year,"currency":s.currency,"payments":payments,"allocations":allocations});
    if !history {
        v["entrySum"] = json!(Entry::balance(&b.entries)?);
        v["projectedAvailable"] = json!(a.available_balance);
        v["entries"]=Value::Array(b.entries.iter().map(|e|json!({"id":e.id,"direction":e.direction,"amount":e.amount,"sourceKind":e.source_kind,"sourceId":e.source_id,
            "effectiveAt":iso(e.effective_at),"recordedAt":iso(e.recorded_at),"resultingAvailableBalance":e.resulting_available_balance})).collect());
        v["charges"]=Value::Array(b.charges.iter().map(|c|json!({"id":c.id,"label":c.label,"status":c.status,"remainingObligation":c.remaining()})).collect());
    }
    Ok(v)
}
pub(super) fn checks(b: &app::Books, school: bool) -> Result<(Vec<Value>, Vec<Value>, bool)> {
    let mut accounts = vec![];
    let mut charges = vec![];
    let mut balanced = true;
    for a in &b.accounts {
        let entries = b
            .entries
            .iter()
            .filter(|e| e.account_id == a.id)
            .cloned()
            .collect::<Vec<_>>();
        let total = Entry::balance(&entries)?;
        let diff = a.available_balance - total;
        balanced &= diff == 0;
        accounts.push(json!({"accountId":a.id,"studentId":a.student_id,"projectedAvailable":a.available_balance,"entrySum":total,"difference":diff}));
    }
    let active = Allocation::active(&b.allocations);
    for c in &b.charges {
        let paid = sum(active
            .iter()
            .filter(|v| v.charge_id == c.id)
            .map(|v| v.amount))?;
        let diff = c.allocated_amount - paid;
        balanced &= diff == 0;
        let mut row = json!({"chargeId":c.id,"projectedAllocated":c.allocated_amount,"settlement":paid,"difference":diff});
        if school {
            row["studentId"] = json!(c.student_id)
        }
        charges.push(row)
    }
    Ok((accounts, charges, balanced))
}
pub(super) fn reconcile(s: &Statement) -> Result<Value> {
    let (mut accounts, charges, balanced) = checks(&s.books, false)?;
    let mut v = accounts.pop().ok_or(Error::Forbidden)?;
    v["charges"] = Value::Array(charges);
    v["balanced"] = json!(balanced);
    Ok(v)
}
