use super::*;

fn receipt(db: &mut Database, id: &str, student: &str, amount: u32) -> Result<Value> {
    post(
        db,
        "commands/record-payment",
        json!({
            "id":id, "method":"cash", "amount":amount, "studentId":student, "academicYearId":"y1",
            "paymentDate":"2026-09-01", "allocation":{"mode":"fifo"}
        }),
    )
}

#[test]
fn payment_by_id() -> Result<()> {
    let mut db = fee_school(false);
    let mut previous = 0;
    for (n, rows, steps) in [
        (1, 17, 540),
        (10, 37, 1070),
        (50, 117, 3180),
        (100, 217, 5820),
    ] {
        for i in previous + 1..=n {
            receipt(&mut db, &format!("r{i}"), "s1", 400 + i)?;
        }
        previous = n;
        let (response, cost) = measure(
            &db,
            staff("GET", "entities/payments/r1", json!({}))?,
            "FROM fee_",
        );
        assert_eq!(
            response?,
            json!({
                "academicYearId":"y1","accountId":"sya:eden:s1:y1:USD","amount":401,
                "createdAt":"2026-09-01T08:30:00.000Z","currency":"USD","id":"r1","kind":"receipt",
                "method":"cash","paymentDate":"2026-09-01T00:00:00.000Z","recordedById":"staff-id",
                "schoolId":"eden","status":"recorded"
            })
        );
        cost.check(
            "payment-by-id",
            n,
            Budget {
                calls: 11,
                targeted: 5,
                rows,
                steps,
            },
        );
    }
    receipt(&mut db, "hidden", "s2", 200)?;
    assert_eq!(
        request(&mut db, "GET", "entities/payments/hidden", json!({}))?["id"],
        "hidden"
    );
    restrict_payment_read_to_class_a(&db);
    assert_eq!(
        request(&mut db, "GET", "entities/payments/r1", json!({}))?["id"],
        "r1"
    );
    let (response, cost) = measure(
        &db,
        staff("GET", "entities/payments/hidden", json!({}))?,
        "FROM fee_",
    );
    assert_eq!(response, Err(Error::Missing));
    cost.check(
        "payment-hidden",
        101,
        Budget {
            calls: 14,
            targeted: 5,
            rows: 218,
            steps: 15200,
        },
    );
    Ok(())
}
