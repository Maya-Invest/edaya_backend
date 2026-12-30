use super::*;

mod fixtures;
use fixtures::*;

fn report(db: &Database) -> Result<Value> {
    dispatch_request(db, report_request()?)
}

#[edaya_foundation::scenario]
fn empty_reversed_and_inconsistent_ledgers_match_the_original_report() -> Result<()> {
    let empty = school_before_fee_enrollment(false);
    let result = report(&empty)?;
    assert_eq!(result, original(&ledger(&empty)?)?);
    assert_eq!(result["balanced"], true);

    let db = reversed_and_partial_payments()?;
    let result = report(&db)?;
    assert_eq!(result, original(&ledger(&db)?)?);
    assert_eq!(result["balanced"], true);
    assert_eq!(result["charges"][0]["settlement"], 230);
    assert_eq!(result["accounts"][1]["entrySum"], 19);

    db.execute_batch("UPDATE fee_accounts SET doc=json_set(doc,'$.availableBalance',9) WHERE student='s2';
                      UPDATE fee_charges SET doc=json_set(doc,'$.allocatedAmount',250) WHERE student='s1';").unwrap();
    let result = report(&db)?;
    assert_eq!(result, original(&ledger(&db)?)?);
    assert_eq!(result["balanced"], false);
    assert_eq!(result["charges"][0]["difference"], 20);
    assert_eq!(result["accounts"][1]["difference"], -10);
    Ok(())
}

#[edaya_foundation::scenario]
fn offsetting_entries_narrow_only_the_final_balance_and_settlements_stay_bounded() -> Result<()> {
    use edaya_school::domain::finance::MAX_AMOUNT;

    let mut db = fee_school(false);
    receipt(&mut db, "a", "s1", 100)?;
    receipt(&mut db, "b", "s1", 100)?;
    // In recording order the two credits exceed i64 before the debits offset them.
    // Bind decimal strings so values above the JS safe integer range reach SQLite intact.
    db.execute("UPDATE fee_entries SET doc=json_set(doc,'$.amount',CAST(?1 AS INTEGER),'$.recordedAt',
        CASE doc->>'$.direction' WHEN 'credit' THEN '2026-09-01T00:00:00Z' ELSE '2026-09-02T00:00:00Z' END)",
        [i64::MAX.to_string()]).unwrap();
    db.execute(
        "UPDATE fee_allocations SET doc=json_set(doc,'$.amount',
        CASE doc->>'$.causedByPaymentId' WHEN 'a' THEN CAST(?1 AS INTEGER) ELSE 1 END)",
        [(MAX_AMOUNT - 1).to_string()],
    )
    .unwrap();
    let result = report(&db)?;
    assert_eq!(result, original(&ledger(&db)?)?);
    assert_eq!(result["accounts"][0]["entrySum"], 0);
    assert_eq!(result["charges"][0]["settlement"], MAX_AMOUNT);

    for amount in [MAX_AMOUNT, -1, i64::MAX] {
        db.execute(
            "UPDATE fee_allocations SET doc=json_set(doc,'$.amount',CAST(?1 AS INTEGER))
            WHERE doc->>'$.causedByPaymentId'='a'",
            [amount.to_string()],
        )
        .unwrap();
        let result = report(&db);
        assert_eq!(result, original(&ledger(&db)?));
        assert_eq!(result, Err(Error::Invalid("Invalid monetary amount")));
    }

    // Account overflow still fails before a malformed settlement.
    db.execute_batch(
        "UPDATE fee_entries SET doc=json_set(doc,'$.amount',1)
        WHERE doc->>'$.direction'='debit'",
    )
    .unwrap();
    let result = report(&db);
    assert_eq!(result, original(&ledger(&db)?));
    assert_eq!(result, Err(Error::Storage));
    Ok(())
}

#[edaya_foundation::scenario]
fn reconciliation_respects_report_and_charge_grants_and_validates_ledger_currency() -> Result<()> {
    let db = restricted_payments()?;
    assert_eq!(report(&db), Err(Error::Forbidden));
    grant_class_a_charges(&db);
    let mut visible = ledger(&db)?;
    visible.charges.retain(|c| c.id == "fee:s1");
    let result = report(&db)?;
    assert_eq!(result, original(&visible)?);
    assert_eq!(result["balanced"], true);
    assert_eq!(result["accounts"].as_array().unwrap().len(), 2);
    assert_eq!(result["charges"].as_array().unwrap().len(), 1);

    change_hidden_currency(&db);
    assert_eq!(
        report(&db),
        Err(Error::Conflict(
            "CURRENCY_MISMATCH",
            "Financial records must use the configured school currency".into()
        ))
    );
    Ok(())
}
