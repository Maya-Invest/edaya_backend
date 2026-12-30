use super::*;
use edaya_school::services::finance::profile;

#[path = "../../sqlite/reconciliation/fixtures.rs"]
mod fixtures;
use fixtures::*;

fn report(db: &Database) -> (Result<Value>, Cost) {
    let req = report_request().unwrap();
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
            receipt(&mut db, &format!("receipt{i}"), &student, 400 + i)?;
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
fn reconciliation_skips_reversed_allocations_and_rejects_currency_before_counting() -> Result<()> {
    let empty = school_before_fee_enrollment(false);
    assert_eq!(report(&empty).0?, original(&ledger(&empty)?)?);
    assert_eq!(profile::take(), (0, 0));

    let db = reversed_and_partial_payments()?;
    assert_eq!(report(&db).0?, original(&ledger(&db)?)?);
    assert_eq!(profile::take(), (10, 3));

    let db = restricted_payments()?;
    grant_class_a_charges(&db);
    change_hidden_currency(&db);
    assert!(matches!(
        report(&db).0,
        Err(Error::Conflict("CURRENCY_MISMATCH", _))
    ));
    assert_eq!(profile::take(), (0, 0));
    Ok(())
}
