use super::*;

fn page(db: &mut Database, mut q: Value) -> Result<Value> {
    q["schoolId"] = json!("eden");
    q["academicYearId"] = json!("y1");
    post(db, "queries/get-finance-billing-page", q)
}

fn detail(db: &mut Database, id: &str) -> Result<Value> {
    post(
        db,
        "queries/get-finance-billing-detail",
        json!({"schoolId":"eden","academicYearId":"y1","chargeId":id}),
    )
}

#[edaya_foundation::scenario]
fn billing_filters_use_the_current_class_and_match_full_details() -> Result<()> {
    let mut db = fee_school(false);
    copy_class(&db, "parallel", "Other section");
    post(
        &mut db,
        "commands/transfer-student",
        json!({
            "enrollmentId":"e1","nextClassGroupId":"parallel","nextEnrollmentId":"e2",
            "effectiveAt":"2026-10-05T00:00:00Z"
        }),
    )?;
    let moved = detail(&mut db, "fee:s1")?;
    let missing = detail(&mut db, "fee:s2")?;
    assert_eq!(moved["classId"], "parallel");
    assert!(missing["classId"].is_null());
    for (filter, expected) in [
        (json!({"studentId":"s2"}), json!([missing])),
        (json!({"chargeId":"fee:s1"}), json!([moved])),
        (json!({"classGroupId":"parallel"}), json!([moved])),
        (json!({"classGroupId":"a"}), json!([])),
        (
            json!({"status":"pending","feeId":"fee","dueFrom":"2026-12-01","dueTo":"2026-12-01"}),
            json!([moved, missing]),
        ),
        (json!({"feeId":"other"}), json!([])),
        (json!({"status":"overdue"}), json!([])),
        (json!({"dueFrom":"2026-12-02"}), json!([])),
        (json!({"dueTo":"2026-11-30"}), json!([])),
    ] {
        assert_eq!(
            page(&mut db, filter.clone())?,
            json!({"total":expected.as_array().unwrap().len(),"rows":expected}),
            "{filter}"
        );
    }
    post(
        &mut db,
        "commands/enroll-student",
        json!({"studentId":"s2","classGroupId":"a","id":"e3"}),
    )?;
    restrict_payment_read_to_class_a(&db);
    assert_eq!(detail(&mut db, "fee:s1")?, Value::Null);
    let visible = detail(&mut db, "fee:s2")?;
    assert_eq!(visible["classId"], "a");
    assert_eq!(
        page(&mut db, json!({}))?,
        json!({"total":1,"rows":[visible]})
    );
    assert_eq!(
        page(&mut db, json!({"studentId":"s1"}))?,
        json!({"total":0,"rows":[]})
    );
    Ok(())
}

fn extra(db: &mut Database, id: &str, name: &str, price: u32, date: Option<&str>) -> Result<()> {
    post(
        db,
        "commands/create-catalog-service",
        json!({
            "id":id,"name":name,"defaultPrice":price,"academicYearId":"y1","currency":"USD",
            "billingTerms":{"kind":"one_time","installments":[]},"status":"active"
        }),
    )?;
    post(
        db,
        "commands/enroll-students-in-service",
        json!({
            "id":id,"catalogServiceId":id,"studentIds":["s1"],"dueDate":date
        }),
    )?;
    Ok(())
}

#[edaya_foundation::scenario]
fn billing_pages_order_nullable_dates_and_integer_balances_before_limiting() -> Result<()> {
    let mut db = fee_school(false);
    extra(&mut db, "two", "École", 2, None)?;
    extra(&mut db, "twenty", "Books", 20, Some("2026-08-01T00:00:00Z"))?;
    post(
        &mut db,
        "commands/adjust-student-charge",
        json!({
            "requestId":"adjust","chargeId":"fee:s1","reason":"reduced","adjustmentAmount":491
        }),
    )?;
    post(
        &mut db,
        "commands/waive-student-charge",
        json!({
            "requestId":"waive","chargeId":"fee:s2","reason":"waived"
        }),
    )?;
    let mut receipt = receipt_cmd("receipt");
    receipt["amount"] = json!(17);
    receipt["allocation"] = json!({"mode":"targeted","targets":[{"chargeId":"fee:s1","amount":2},{"chargeId":"twenty","amount":10}]});
    post(&mut db, "commands/record-payment", receipt)?;
    let adjusted = detail(&mut db, "fee:s1")?;
    let waived = detail(&mut db, "fee:s2")?;
    let two = detail(&mut db, "two")?;
    let twenty = detail(&mut db, "twenty")?;
    assert_eq!(adjusted["availableCredit"], 5);
    assert_eq!(adjusted["overdue"], 8);
    assert_eq!(waived["netAmount"], 0);
    assert!(two["dueDate"].is_null());
    for (sort, asc, desc) in [
        (
            "dueDate",
            [&twenty, &adjusted, &waived, &two],
            [&adjusted, &waived, &twenty, &two],
        ),
        (
            "net",
            [&waived, &two, &adjusted, &twenty],
            [&twenty, &adjusted, &two, &waived],
        ),
        (
            "remaining",
            [&waived, &two, &adjusted, &twenty],
            [&twenty, &adjusted, &two, &waived],
        ),
        (
            "applied",
            [&waived, &two, &adjusted, &twenty],
            [&twenty, &adjusted, &waived, &two],
        ),
        (
            "label",
            [&twenty, &adjusted, &waived, &two],
            [&two, &adjusted, &waived, &twenty],
        ),
        (
            "student",
            [&waived, &adjusted, &twenty, &two],
            [&adjusted, &twenty, &two, &waived],
        ),
        (
            "status",
            [&adjusted, &twenty, &two, &waived],
            [&waived, &two, &adjusted, &twenty],
        ),
    ] {
        for (direction, expected) in [("asc", asc), ("desc", desc)] {
            for offset in [0, 2, 4] {
                let query = json!({"sort":sort,"direction":direction,"offset":offset,"limit":2});
                let rows = &expected[offset..(offset + 2).min(4)];
                assert_eq!(
                    page(&mut db, query.clone())?,
                    json!({"total":4,"rows":rows}),
                    "{query}"
                );
            }
        }
    }
    assert_eq!(
        page(&mut db, json!({"due":"outstanding"}))?,
        json!({"total":3,"rows":[adjusted,twenty,two]})
    );
    assert_eq!(
        page(&mut db, json!({"due":"overdue"}))?,
        json!({"total":2,"rows":[adjusted,twenty]})
    );
    assert_eq!(
        page(&mut db, json!({"dueFrom":"2026-01-01"}))?,
        json!({"total":3,"rows":[adjusted,waived,twenty]})
    );
    Ok(())
}

#[edaya_foundation::scenario]
fn billing_search_matches_trimmed_unicode_names_and_labels_and_validates_utf16() -> Result<()> {
    let mut db = fee_school(false);
    db.execute_batch("UPDATE students SET name_key='élise test',doc=json_set(doc,'$.firstName','Élise') WHERE id='s2';").unwrap();
    extra(&mut db, "club", "ÉCOLE Klub", 2, None)?;
    let student = detail(&mut db, "fee:s2")?;
    let club = detail(&mut db, "club")?;
    for (search, row) in [
        (" éLIsE t ", &student),
        ("  écoLe ", &club),
        ("KLUB", &club),
    ] {
        assert_eq!(
            page(&mut db, json!({"search":search}))?,
            json!({"total":1,"rows":[row]})
        );
    }
    assert_eq!(
        page(&mut db, json!({"search":"ecole"}))?,
        json!({"total":0,"rows":[]})
    );
    for bad in [
        json!({"limit":0}),
        json!({"limit":101}),
        json!({"search":format!("{} ","🧾".repeat(100))}),
    ] {
        assert_eq!(page(&mut db, bad), Err(Error::Invalid("Invalid page")));
    }
    assert_eq!(
        page(&mut db, json!({"limit":100,"search":"🧾".repeat(100)}))?,
        json!({"total":0,"rows":[]})
    );
    assert_eq!(
        post(
            &mut db,
            "queries/get-finance-billing-page",
            json!({"schoolId":"eden"})
        ),
        Err(Error::Invalid("Year required"))
    );
    Ok(())
}

#[edaya_foundation::scenario]
fn billing_validates_visible_money_even_on_an_empty_page() -> Result<()> {
    let mut db = fee_school(false);
    let mut receipt = receipt_cmd("hidden");
    receipt["studentId"] = json!("s2");
    post(&mut db, "commands/record-payment", receipt)?;
    let first = detail(&mut db, "fee:s1")?;
    for table in [
        "fee_charges",
        "fee_accounts",
        "fee_payments",
        "fee_entries",
        "fee_allocations",
    ] {
        let target = if table == "fee_charges" {
            " WHERE student='s2'"
        } else {
            ""
        };
        db.execute_batch(&format!(
            "UPDATE {table} SET doc=json_set(doc,'$.currency','EUR'){target}"
        ))
        .unwrap();
        for filter in [json!({"limit":1}), json!({"studentId":"s1","offset":99})] {
            assert!(
                matches!(
                    page(&mut db, filter),
                    Err(Error::Conflict("CURRENCY_MISMATCH", _))
                ),
                "{table}"
            );
        }
        assert!(
            matches!(
                detail(&mut db, "fee:s1"),
                Err(Error::Conflict("CURRENCY_MISMATCH", _))
            ),
            "{table}"
        );
        db.execute_batch(&format!(
            "UPDATE {table} SET doc=json_set(doc,'$.currency','USD'){target}"
        ))
        .unwrap();
    }
    db.execute_batch(
        "UPDATE fee_charges SET doc=json_set(doc,'$.currency','EUR') WHERE student='s2'",
    )
    .unwrap();
    restrict_payment_read_to_class_a(&db);
    assert_eq!(page(&mut db, json!({}))?, json!({"total":1,"rows":[first]}));
    Ok(())
}

#[edaya_foundation::scenario]
fn billing_uses_charge_installments_even_without_a_dashboard_projection() -> Result<()> {
    let mut db = fee_school(false);
    extra(&mut db, "small", "Books", 2, None)?;
    db.execute_batch("DELETE FROM dashboard_dues WHERE charge='fee:s1'")
        .unwrap();
    let first = detail(&mut db, "fee:s1")?;
    for sort in ["net", "remaining"] {
        assert_eq!(
            page(&mut db, json!({"sort":sort,"due":"outstanding","limit":1}))?,
            json!({"total":3,"rows":[first]})
        );
    }
    for (at, total) in [
        ("2026-08-01T00:00:00.000Z", 0),
        ("2026-08-01T00:00:00.000001Z", 1),
    ] {
        let result = edaya_foundation::atomic(&db, |tx| {
            let req = staff(
                "POST",
                "queries/get-finance-billing-page",
                json!({
                    "schoolId":"eden","academicYearId":"y1","studentId":"s1","due":"overdue"
                }),
            )?;
            let repo = Store::open(FixtureSql(tx), &req.school)?;
            dispatch(&repo, req, at.parse().unwrap())
        })?;
        assert_eq!(result["total"], total, "{at}");
        if total > 0 {
            assert_eq!(result["rows"], json!([first]));
        }
    }
    Ok(())
}

#[edaya_foundation::scenario]
fn paying_the_first_installment_clears_overdue_but_preserves_future_dues() -> Result<()> {
    let mut db = fee_school(false);
    let mut receipt = receipt_cmd("first");
    receipt["amount"] = json!(251);
    post(&mut db, "commands/record-payment", receipt)?;
    post(
        &mut db,
        "commands/cancel-student-charge",
        json!({"requestId":"cancel","chargeId":"fee:s2","reason":"duplicate"}),
    )?;
    let paid = detail(&mut db, "fee:s1")?;
    let cancelled = detail(&mut db, "fee:s2")?;
    assert_eq!(paid["remaining"], 250);
    assert_eq!(paid["overdue"], 0);
    assert_eq!(cancelled["netAmount"], 0);
    assert_eq!(
        page(&mut db, json!({"due":"overdue"}))?,
        json!({"total":0,"rows":[]})
    );
    assert_eq!(
        page(&mut db, json!({"due":"outstanding"}))?,
        json!({"total":1,"rows":[paid]})
    );
    assert_eq!(
        page(&mut db, json!({"sort":"net","direction":"asc"}))?,
        json!({"total":2,"rows":[cancelled,paid]})
    );
    Ok(())
}

#[edaya_foundation::scenario]
fn billing_caps_overdue_at_the_reduced_balance_and_keeps_unapplied_credit() -> Result<()> {
    let mut db = fee_school(false);
    post(
        &mut db,
        "commands/adjust-student-charge",
        json!({"requestId":"adjust","chargeId":"fee:s1","adjustmentAmount":491,"reason":"reduced"}),
    )?;
    let mut payment = receipt_cmd("partial");
    payment["amount"] = json!(17);
    payment["allocation"] = json!({"mode":"targeted","targets":[{"chargeId":"fee:s1","amount":2}]});
    post(&mut db, "commands/record-payment", payment)?;

    let repo = Store::open(FixtureSql(&db), &SchoolId::new("eden")?)?;
    let (session, filter, at) = page_context(&repo)?;
    let page = edaya_school::services::finance::billing_page(&repo, &session.actor, &filter, at)?;
    assert_eq!(page.total, 1);
    let row = &page.rows[0];
    assert_eq!(row.account_id.as_deref(), Some("sya:eden:s1:y1:USD"));
    assert_eq!(row.available_credit, 15);
    assert_eq!(row.net_amount, 10);
    assert_eq!(row.remaining, 8);
    assert_eq!(row.overdue, 8);
    Ok(())
}

#[edaya_foundation::scenario]
fn undated_billing_detail_and_page_omit_only_the_installment_date() -> Result<()> {
    let mut db = fee_school(false);
    extra(&mut db, "two", "Books", 2, None)?;
    let expected = json!({
        "id":"two","enrollmentId":"two","studentId":"s1","classId":"a",
        "studentName":"Ben Test","schoolId":"eden","academicYearId":"y1",
        "accountId":null,"catalogServiceId":"two","label":"Books","currency":"USD",
        "status":"pending","expectedAmount":2,"netAmount":2,"remaining":2,"overdue":0,
        "allocatedAmount":0,"availableCredit":0,"dueDate":null,
        "installments":[{"id":"two-installment-1","label":"Due","expectedAmount":2}],
        "createdAt":"2026-09-01T08:30:00.000Z","updatedAt":null,
        "adjustedAt":null,"adjustedById":null,"adjustmentAmount":0,"adjustmentReason":null,
        "waivedAt":null,"waivedById":null,"waiverAmount":0,"waiverReason":null,
        "cancellationReason":null,"cancelledAt":null,"cancelledById":null
    });
    assert_eq!(
        page(&mut db, json!({"chargeId":"two"}))?,
        json!({"total":1,"rows":[expected]})
    );
    let mut query = json!({"schoolId":"eden","academicYearId":"y1","chargeId":"two","offset":4});
    let route = "queries/get-finance-billing-detail";
    assert_eq!(post(&mut db, route, query.clone())?, expected);
    query["dueFrom"] = json!("2026-01-01");
    assert_eq!(post(&mut db, route, query.clone())?, Value::Null);
    query["offset"] = json!(-1);
    assert_eq!(
        post(&mut db, route, query.clone()),
        Err(Error::Invalid("Invalid request body"))
    );
    query["offset"] = json!(0);
    query["limit"] = json!(0);
    assert_eq!(
        post(&mut db, route, query),
        Err(Error::Invalid("Invalid page"))
    );
    Ok(())
}
