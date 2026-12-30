use super::*;
use edaya_school::{
    domain::{
        access::authorization::StudentScope,
        finance::{Allocation, Entry, sum},
    },
    ports::finance::{Books, Finance},
    services::finance::profile,
};

fn ledger(db: &Database) -> Result<Books> {
    Store::open(FixtureSql(db), &SchoolId::new("eden")?)?.ledger(&vec![(
        YearId::new("y1")?,
        StudentScope {
            all: true,
            ids: vec![],
            classes: vec![],
        },
    )])
}

// The original per-row calculation is a reference for the whole response,
// including the distinct account and charge order supplied by the store.
fn original(b: &Books) -> Result<Value> {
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
        let actual = Entry::balance(&entries)?;
        let difference = a.available_balance - actual;
        balanced &= difference == 0;
        accounts.push(json!({"accountId":a.id,"studentId":a.student_id,
            "projectedAvailable":a.available_balance,"entrySum":actual,"difference":difference}));
    }
    let active = Allocation::active(&b.allocations);
    for c in &b.charges {
        let actual = sum(active
            .iter()
            .filter(|a| a.charge_id == c.id)
            .map(|a| a.amount))?;
        let difference = c.allocated_amount - actual;
        balanced &= difference == 0;
        charges.push(json!({"chargeId":c.id,"studentId":c.student_id,
            "projectedAllocated":c.allocated_amount,"settlement":actual,"difference":difference}));
    }
    Ok(
        json!({"schoolId":"eden","academicYearId":"y1","balanced":balanced,
        "accounts":accounts,"charges":charges}),
    )
}

fn report(db: &Database) -> (Result<Value>, Cost) {
    let req = staff(
        "POST",
        "queries/get-finance-reconciliation",
        json!({"schoolId":"eden","academicYearId":"y1"}),
    )
    .unwrap();
    profile::take();
    measure(db, req, "FROM fee_")
}

#[test]
fn reconciliation_visits_each_entry_and_active_allocation_once() -> Result<()> {
    let mut db = fee_school(false);
    let mut previous = 0;
    for n in [2, 10, 50, 100] {
        billing::grow(&db, n);
        for i in previous + 1..=n {
            let student = if i <= 2 {
                format!("s{i}")
            } else {
                format!("audit{i}")
            };
            payment::receipt(&mut db, &format!("receipt{i}"), &student, 400 + i)?;
        }
        previous = n;
        let books = ledger(&db)?;
        assert_eq!(
            (books.accounts.len(), books.charges.len()),
            (n as usize, n as usize)
        );
        let (response, cost) = report(&db);
        assert_eq!(response?, original(&books)?);
        let counts = profile::take();
        eprintln!("reconciliation visits,{n},{counts:?}");
        assert_eq!(counts, (2 * n as usize, n as usize));
        // Six ledger reads, including the separately scoped charge list.
        // Allow 15% VM headroom over 332 fixed steps and 180 per account.
        cost.check(
            "reconciliation",
            n,
            Budget {
                calls: 15,
                targeted: 6,
                rows: 16 + 7 * n as usize,
                steps: 382 + 207 * n as i32,
            },
        );
    }
    Ok(())
}

#[test]
fn empty_reversed_and_inconsistent_ledgers_match_the_original_report() -> Result<()> {
    let empty = school_before_fee_enrollment(false);
    let result = report(&empty).0?;
    assert_eq!(result, original(&ledger(&empty)?)?);
    assert_eq!(result["balanced"], true);
    assert_eq!(profile::take(), (0, 0));

    let mut db = fee_school(false);
    payment::receipt(&mut db, "undo", "s1", 300)?;
    let statement = post(
        &mut db,
        "queries/get-student-account-statement",
        json!({"studentId":"s1","academicYearId":"y1"}),
    )?;
    post(
        &mut db,
        "commands/reverse-payment",
        json!({"paymentId":"undo","reverseAllocationIds":[statement["allocations"][0]["id"]]}),
    )?;
    payment::receipt(&mut db, "part1", "s1", 120)?;
    payment::receipt(&mut db, "part2", "s1", 110)?;
    payment::receipt(&mut db, "excess", "s2", 520)?;
    let result = report(&db).0?;
    assert_eq!(result, original(&ledger(&db)?)?);
    assert_eq!(result["balanced"], true);
    assert_eq!(result["charges"][0]["settlement"], 230);
    assert_eq!(result["accounts"][1]["entrySum"], 19);
    assert_eq!(profile::take(), (10, 3));

    db.execute_batch("UPDATE fee_accounts SET doc=json_set(doc,'$.availableBalance',9) WHERE student='s2';
                      UPDATE fee_charges SET doc=json_set(doc,'$.allocatedAmount',250) WHERE student='s1';").unwrap();
    let result = report(&db).0?;
    assert_eq!(result, original(&ledger(&db)?)?);
    assert_eq!(result["balanced"], false);
    assert_eq!(result["charges"][0]["difference"], 20);
    assert_eq!(result["accounts"][1]["difference"], -10);
    Ok(())
}

#[test]
fn offsetting_entries_narrow_only_the_final_balance_and_settlements_stay_bounded() -> Result<()> {
    use edaya_school::domain::finance::MAX_AMOUNT;

    let mut db = fee_school(false);
    payment::receipt(&mut db, "a", "s1", 100)?;
    payment::receipt(&mut db, "b", "s1", 100)?;
    // In recording order the two credits exceed i64 before the debits offset them.
    db.execute("UPDATE fee_entries SET doc=json_set(doc,'$.amount',?1,'$.recordedAt',
        CASE doc->>'$.direction' WHEN 'credit' THEN '2026-09-01T00:00:00Z' ELSE '2026-09-02T00:00:00Z' END)",
        [i64::MAX]).unwrap();
    db.execute(
        "UPDATE fee_allocations SET doc=json_set(doc,'$.amount',
        CASE doc->>'$.causedByPaymentId' WHEN 'a' THEN ?1 ELSE 1 END)",
        [MAX_AMOUNT - 1],
    )
    .unwrap();
    let result = report(&db).0?;
    assert_eq!(result, original(&ledger(&db)?)?);
    assert_eq!(result["accounts"][0]["entrySum"], 0);
    assert_eq!(result["charges"][0]["settlement"], MAX_AMOUNT);

    for amount in [MAX_AMOUNT, -1, i64::MAX] {
        db.execute(
            "UPDATE fee_allocations SET doc=json_set(doc,'$.amount',?1)
            WHERE doc->>'$.causedByPaymentId'='a'",
            [amount],
        )
        .unwrap();
        let result = report(&db).0;
        assert_eq!(result, original(&ledger(&db)?));
        assert_eq!(result, Err(Error::Invalid("Invalid monetary amount")));
    }

    // Account overflow still fails before a malformed settlement.
    db.execute_batch(
        "UPDATE fee_entries SET doc=json_set(doc,'$.amount',1)
        WHERE doc->>'$.direction'='debit'",
    )
    .unwrap();
    let result = report(&db).0;
    assert_eq!(result, original(&ledger(&db)?));
    assert_eq!(result, Err(Error::Storage));
    Ok(())
}

#[test]
fn reconciliation_respects_report_and_charge_grants_and_validates_ledger_currency() -> Result<()> {
    let mut db = fee_school(false);
    payment::receipt(&mut db, "first", "s1", 100)?;
    payment::receipt(&mut db, "second", "s2", 150)?;
    restrict_payment_read_to_class_a(&db);
    assert_eq!(report(&db).0, Err(Error::Forbidden));

    // Both accounts are visible but only class A charges may be reconciled.
    db.execute_batch(
        r#"UPDATE profiles SET doc=json_set(doc,'$.grants',json('[
        {"permission":"FINANCIAL_REPORT_READ","source":"manual","scopes":[{"kind":"school"}]},
        {"permission":"OVERDUE_BALANCE_READ","source":"manual","academicYearId":"y1",
            "scopes":[{"kind":"class_group","classGroupId":"a"}]}
    ]')) WHERE kind='staff';
    UPDATE fee_allocations SET doc=json_set(doc,'$.amount',-1) WHERE charge='fee:s2';"#,
    )
    .unwrap();
    let mut visible = ledger(&db)?;
    visible.charges.retain(|c| c.id == "fee:s1");
    let result = report(&db).0?;
    assert_eq!(result, original(&visible)?);
    assert_eq!(result["balanced"], true);
    assert_eq!(result["accounts"].as_array().unwrap().len(), 2);
    assert_eq!(result["charges"].as_array().unwrap().len(), 1);

    db.execute_batch(
        "UPDATE fee_allocations SET doc=json_set(doc,'$.currency','EUR') WHERE charge='fee:s2'",
    )
    .unwrap();
    assert_eq!(
        report(&db).0,
        Err(Error::Conflict(
            "CURRENCY_MISMATCH",
            "Financial records must use the configured school currency".into()
        ))
    );
    assert_eq!(profile::take(), (0, 0));
    Ok(())
}
