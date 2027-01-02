use super::*;

fn page(db: &mut Database, mut q: Value) -> Result<Value> {
    q["schoolId"] = json!("eden");
    q["academicYearId"] = json!("y1");
    post(db, "queries/get-finance-payments-page", q)
}

fn expected(id: &str, amount: i64, date: &str) -> Value {
    json!({
        "id":id,"accountId":"sya:eden:s1:y1:USD","academicYearId":"y1","schoolId":"eden",
        "studentId":"s1","studentName":"Ben Test","classId":"a",
        "amount":amount,"currency":"USD","paymentDate":format!("{date}T00:00:00.000Z"),
        "kind":"receipt","method":"cash","status":"recorded",
        "createdAt":"2026-09-01T08:30:00.000Z","recordedById":"staff-id",
        "hasActiveAllocations":true,"reference":null,"notes":null,
        "reversedAt":null,"reversedById":null,"reversesPaymentId":null,"reversedByPaymentId":null
    })
}

#[edaya_foundation::scenario]
fn payment_page_reports_settlements_independently_of_payment_reversal() -> Result<()> {
    let mut db = fee_school(false);
    let mut first = receipt_cmd("b");
    first["amount"] = json!(10);
    first["reference"] = json!("ÉCOLE K12");
    first["notes"] = json!("Supplies");
    post(&mut db, "commands/record-payment", first)?;
    let mut released = expected("b", 10, "2026-09-01");
    released["reference"] = json!("ÉCOLE K12");
    released["notes"] = json!("Supplies");
    let statement = post(
        &mut db,
        "queries/get-student-account-statement",
        json!({"academicYearId":"y1","studentId":"s1"}),
    )?;
    post(
        &mut db,
        "commands/reverse-allocation",
        json!({"allocationId":statement["allocations"][0]["id"]}),
    )?;
    released["hasActiveAllocations"] = json!(false);

    // A different payment on the same account remains allocated even after
    // reversing the receipt using the available balance.
    let mut second = receipt_cmd("c");
    second["amount"] = json!(2);
    second["allocation"] = json!({"mode":"targeted","targets":[{"chargeId":"fee:s1","amount":2}]});
    post(&mut db, "commands/record-payment", second)?;
    post(
        &mut db,
        "commands/reverse-payment",
        json!({"paymentId":"c"}),
    )?;
    let mut reversed = expected("c", 2, "2026-09-01");
    reversed["status"] = json!("reversed");
    reversed["reversedAt"] = json!("2026-09-01T08:30:00.000Z");
    reversed["reversedById"] = json!("staff-id");

    let mut third = receipt_cmd("a");
    third["paymentDate"] = json!("2026-08-01");
    post(&mut db, "commands/record-payment", third)?;
    let active = expected("a", 400, "2026-08-01");

    let repo = Store::open(FixtureSql(&db), &SchoolId::new("eden")?)?;
    let (session, filter, at) = page_context(&repo)?;
    let payments = edaya_school::services::finance::payment_page(&repo, &session.actor, &filter)?;
    let [released_item, reversed_item, active_item] = payments.rows.as_slice() else {
        panic!("expected three receipts");
    };
    assert_eq!(released_item.payment.id, "b");
    assert_eq!(released_item.payment.status, "recorded");
    assert!(!released_item.has_active_allocations);
    assert_eq!(reversed_item.payment.id, "c");
    assert_eq!(reversed_item.payment.status, "reversed");
    assert_eq!(reversed_item.payment.reversed_at, Some(at));
    assert!(reversed_item.has_active_allocations);
    assert_eq!(active_item.payment.id, "a");
    assert!(active_item.has_active_allocations);

    assert_eq!(
        page(&mut db, json!({}))?,
        json!({"total":3,"rows":[released,reversed,active]})
    );
    for (filter, row) in [
        (json!({"search":" écoLe "}), &released),
        (json!({"search":"K12"}), &released),
        (json!({"paymentId":"a"}), &active),
        (json!({"status":"reversed"}), &reversed),
    ] {
        assert_eq!(page(&mut db, filter)?, json!({"total":1,"rows":[row]}));
    }
    for (sort, asc, desc) in [
        (
            "paymentDate",
            [&active, &released, &reversed],
            [&released, &reversed, &active],
        ),
        (
            "amount",
            [&reversed, &released, &active],
            [&active, &released, &reversed],
        ),
        (
            "status",
            [&active, &released, &reversed],
            [&reversed, &active, &released],
        ),
    ] {
        for (direction, rows) in [("asc", asc), ("desc", desc)] {
            for offset in 0..=3 {
                let query = json!({"sort":sort,"direction":direction,"offset":offset,"limit":1});
                let expected = &rows[offset..(offset + 1).min(3)];
                assert_eq!(
                    page(&mut db, query.clone())?,
                    json!({"total":3,"rows":expected}),
                    "{query}"
                );
            }
        }
    }
    Ok(())
}

#[edaya_foundation::scenario]
fn payment_page_limits_totals_and_currency_checks_to_the_authorized_ledger() -> Result<()> {
    let mut db = fee_school(false);
    db.execute_batch("UPDATE students SET name_key='élise test',doc=json_set(doc,'$.firstName','Élise') WHERE id='s2'").unwrap();
    post(&mut db, "commands/record-payment", receipt_cmd("z"))?;
    let visible = expected("z", 400, "2026-09-01");
    let mut other = receipt_cmd("a");
    other["studentId"] = json!("s2");
    post(&mut db, "commands/record-payment", other)?;
    let mut hidden = expected("a", 400, "2026-09-01");
    hidden["accountId"] = json!("sya:eden:s2:y1:USD");
    hidden["studentId"] = json!("s2");
    hidden["studentName"] = json!("Élise Test");
    hidden["classId"] = Value::Null;
    assert_eq!(
        page(&mut db, json!({"sort":"student"}))?,
        json!({"total":2,"rows":[hidden,visible]})
    );
    assert_eq!(
        page(&mut db, json!({"sort":"student","direction":"asc"}))?,
        json!({"total":2,"rows":[visible,hidden]})
    );
    for filter in [json!({"studentId":"s2"}), json!({"search":" éLIsE T "})] {
        assert_eq!(page(&mut db, filter)?, json!({"total":1,"rows":[hidden]}));
    }
    assert_eq!(
        page(&mut db, json!({"classGroupId":"a"}))?,
        json!({"total":1,"rows":[visible]})
    );
    assert_eq!(
        page(&mut db, json!({"limit":101})),
        Err(Error::Invalid("Invalid page"))
    );
    assert_eq!(
        page(&mut db, json!({"search":"🧾".repeat(101)})),
        Err(Error::Invalid("Invalid page"))
    );

    db.execute_batch("UPDATE fee_allocations SET doc=json_set(doc,'$.currency','EUR') WHERE doc->>'$.causedByPaymentId'='a'").unwrap();
    for filter in [
        json!({"paymentId":"z","offset":99}),
        json!({"studentId":"s1","limit":0}),
    ] {
        assert!(matches!(
            page(&mut db, filter),
            Err(Error::Conflict("CURRENCY_MISMATCH", _))
        ));
    }
    restrict_payment_read_to_class_a(&db);
    assert_eq!(
        page(&mut db, json!({"limit":1}))?,
        json!({"total":1,"rows":[visible]})
    );
    assert_eq!(
        page(&mut db, json!({"offset":1}))?,
        json!({"total":1,"rows":[]})
    );
    for filter in [
        json!({"paymentId":"a"}),
        json!({"search":"élise"}),
        json!({"studentId":"s2"}),
    ] {
        assert_eq!(page(&mut db, filter)?, json!({"total":0,"rows":[]}));
    }
    Ok(())
}
