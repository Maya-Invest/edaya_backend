use super::*;

// One ledger query per request. Allow about 15% above the higher VM cost
// for each grant shape (143 school-wide, 210 with class filtering).
const VISIBLE: Budget = Budget {
    calls: 7,
    targeted: 1,
    rows: 11,
    steps: 165,
};
const HIDDEN: Budget = Budget {
    calls: 10,
    targeted: 1,
    rows: 12,
    steps: 240,
};

pub(super) fn receipt(db: &mut Database, id: &str, student: &str, amount: u32) -> Result<Value> {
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
    for n in [1, 10, 50, 100] {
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
        assert_eq!(cost.target_rows.get(), 1);
        cost.check("payment-by-id", n, VISIBLE);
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
    assert_eq!(cost.target_rows.get(), 0);
    cost.check("payment-hidden", 101, HIDDEN);
    Ok(())
}

#[test]
fn account_by_id() -> Result<()> {
    let mut db = fee_school(false);
    receipt(&mut db, "first", "s1", 701)?;
    let mut previous = 1;
    for n in [1, 10, 50, 100] {
        for i in previous + 1..=n {
            db.execute("INSERT INTO students(sort_key,name_key,reverse_key,identifier_key,compact_key,global_key,doc)
                SELECT sort_key,name_key,reverse_key,identifier_key,compact_key,global_key,json_set(doc,'$.id','audit'||?1)
                FROM students WHERE id='s1'", [i]).unwrap();
            receipt(&mut db, &format!("r{i}"), &format!("audit{i}"), 400 + i)?;
        }
        previous = n;
        let (response, cost) = measure(
            &db,
            staff(
                "GET",
                "entities/student-year-accounts/sya:eden:s1:y1:USD",
                json!({}),
            )?,
            "FROM fee_",
        );
        assert_eq!(
            response?,
            json!({
                "id":"sya:eden:s1:y1:USD","schoolId":"eden","studentId":"s1","academicYearId":"y1",
                "currency":"USD","availableBalance":200,"createdAt":"2026-09-01T08:30:00.000Z",
                "updatedAt":"2026-09-01T08:30:00.000Z"
            })
        );
        assert_eq!(cost.target_rows.get(), 1);
        cost.check("account-by-id", n, VISIBLE);
    }
    restrict_payment_read_to_class_a(&db);
    let (response, cost) = measure(
        &db,
        staff(
            "GET",
            "entities/student-year-accounts/sya:eden:audit2:y1:USD",
            json!({}),
        )?,
        "FROM fee_",
    );
    assert_eq!(response, Err(Error::Missing));
    assert_eq!(cost.target_rows.get(), 0);
    cost.check("account-hidden", 100, HIDDEN);
    Ok(())
}

#[test]
fn payment_page_deep_offset() -> Result<()> {
    let mut db = fee_school(false);
    receipt(&mut db, "z", "s1", 401)?;
    let mut previous = 0;
    for n in [1, 10, 50, 100] {
        for i in previous + 1..=n {
            db.execute("INSERT INTO students(sort_key,name_key,reverse_key,identifier_key,compact_key,global_key,doc)
                SELECT sort_key,name_key,reverse_key,identifier_key,compact_key,global_key,json_set(doc,'$.id','audit'||?1)
                FROM students WHERE id='s1'", [i]).unwrap();
            db.execute(
                "INSERT INTO enrollments(doc)
                SELECT json_set(doc,'$.id','placement'||?1,'$.studentId','audit'||?1)
                FROM enrollments WHERE id='e1'",
                [i],
            )
            .unwrap();
            receipt(&mut db, &format!("r{i}"), &format!("audit{i}"), 401)?;
        }
        previous = n;
        // All amounts tie. The original payment sorts last by ID at every size.
        let req = staff(
            "POST",
            "queries/get-finance-payments-page",
            json!({
                "schoolId":"eden","academicYearId":"y1","sort":"amount","limit":1,"offset":n
            }),
        )?;
        let (response, cost) = measure(&db, req, "WITH finance_matches");
        let mut expected = json!({
            "academicYearId":"y1","accountId":"sya:eden:s1:y1:USD","amount":401,
            "createdAt":"2026-09-01T08:30:00.000Z","currency":"USD","id":"z","kind":"receipt",
            "method":"cash","paymentDate":"2026-09-01T00:00:00.000Z","recordedById":"staff-id",
            "schoolId":"eden","status":"recorded","studentId":"s1","studentName":"Ben Test",
            "classId":"a","hasActiveAllocations":true,"notes":null,"reference":null,"reversedAt":null,
            "reversedById":null,"reversesPaymentId":null,"reversedByPaymentId":null
        });
        assert_eq!(response?, json!({"total":n+1,"rows":[expected]}));
        // Allow about 15% VM headroom. Count and sort grow independently
        // of the two detail batches and the ledger-wide currency check.
        eprintln!("payment-page-selection,{n},{}", cost.target_steps.get());
        assert!(cost.target_steps.get() <= 150 + 43 * n as i32);
        assert_eq!(cost.target_rows.get(), 1);
        cost.check(
            "payment-page-deep",
            n,
            Budget {
                calls: 11,
                targeted: 1,
                rows: 14,
                steps: 650 + 81 * n as i32,
            },
        );

        db.execute_batch("UPDATE fee_payments SET doc=json_set(doc,'$.reference','REÇU '||id)")
            .unwrap();
        let req = staff(
            "POST",
            "queries/get-finance-payments-page",
            json!({"schoolId":"eden","academicYearId":"y1","limit":1,"search":"reçu z"}),
        )?;
        let (response, cost) = measure(&db, req, "WITH finance_matches");
        expected["reference"] = json!("REÇU z");
        assert_eq!(response?, json!({"total":1,"rows":[expected]}));
        cost.check_bytes("payment-unicode-references", n, 4767);
        cost.check(
            "payment-unicode-references",
            n,
            Budget {
                calls: 11,
                targeted: 1,
                rows: 14,
                steps: 673 + 66 * n as i32,
            },
        );
        db.execute_batch("UPDATE fee_payments SET doc=json_remove(doc,'$.reference')")
            .unwrap();
    }
    Ok(())
}
