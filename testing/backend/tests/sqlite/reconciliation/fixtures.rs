use super::*;
use edaya_school::{
    domain::{
        access::authorization::StudentScope,
        finance::{Allocation, Entry, sum},
    },
    ports::finance::{Books, Finance},
};

pub(super) fn ledger(db: &Database) -> Result<Books> {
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
pub(super) fn original(b: &Books) -> Result<Value> {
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

pub(super) fn report_request() -> Result<SchoolRequest> {
    staff(
        "POST",
        "queries/get-finance-reconciliation",
        json!({"schoolId":"eden","academicYearId":"y1"}),
    )
}

pub(super) fn reversed_and_partial_payments() -> Result<Database> {
    let mut db = fee_school(false);
    receipt(&mut db, "undo", "s1", 300)?;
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
    receipt(&mut db, "part1", "s1", 120)?;
    receipt(&mut db, "part2", "s1", 110)?;
    receipt(&mut db, "excess", "s2", 520)?;
    Ok(db)
}

pub(super) fn restricted_payments() -> Result<Database> {
    let mut db = fee_school(false);
    receipt(&mut db, "first", "s1", 100)?;
    receipt(&mut db, "second", "s2", 150)?;
    restrict_payment_read_to_class_a(&db);
    Ok(db)
}

pub(super) fn grant_class_a_charges(db: &Database) {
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
}

pub(super) fn change_hidden_currency(db: &Database) {
    db.execute_batch(
        "UPDATE fee_allocations SET doc=json_set(doc,'$.currency','EUR') WHERE charge='fee:s2'",
    )
    .unwrap();
}
