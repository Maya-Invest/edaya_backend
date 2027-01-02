use super::*;

pub(super) fn grow(db: &Database, n: u32) {
    for i in count_rows(db, "fee_charges") + 1..=n {
        db.execute("INSERT INTO students(sort_key,name_key,reverse_key,identifier_key,compact_key,global_key,doc)
                SELECT sort_key,name_key,reverse_key,identifier_key,compact_key,global_key,json_set(doc,'$.id','audit'||?1)
                FROM students WHERE id='s1'",[i]).unwrap();
        db.execute(
            "INSERT INTO fee_enrollments(doc)
                SELECT json_set(doc,'$.id','subscription'||?1,'$.studentId','audit'||?1)
                FROM fee_enrollments WHERE student='s1' LIMIT 1",
            [i],
        )
        .unwrap();
        db.execute("INSERT INTO fee_charges(doc)
                SELECT json_set(doc,'$.id','charge'||?1,'$.studentId','audit'||?1,'$.enrollmentId','subscription'||?1)
                FROM fee_charges WHERE student='s1' LIMIT 1",[i]).unwrap();
    }
}

fn expected_charge(id: &str, student: &str, enrollment: &str, class: Option<&str>) -> Value {
    json!({
        "id":id,"enrollmentId":enrollment,"studentId":student,"classId":class,
        "studentName":"Ben Test","schoolId":"eden","academicYearId":"y1",
        "accountId":null,"catalogServiceId":"fee","label":"Supplies","currency":"USD",
        "status":"pending","expectedAmount":501,"netAmount":501,"remaining":501,"overdue":251,
        "allocatedAmount":0,"availableCredit":0,"dueDate":"2026-12-01T00:00:00.000Z",
        "installments":[
            {"id":"fee:s1-installment-1","label":"A","dueDate":"2026-08-01T00:00:00.000Z","expectedAmount":251},
            {"id":"fee:s1-installment-2","label":"B","dueDate":"2026-12-01T00:00:00.000Z","expectedAmount":250}
        ],
        "createdAt":"2026-09-01T08:30:00.000Z","updatedAt":null,
        "adjustedAt":null,"adjustedById":null,"adjustmentAmount":0,"adjustmentReason":null,
        "waivedAt":null,"waivedById":null,"waiverAmount":0,"waiverReason":null,
        "cancellationReason":null,"cancelledAt":null,"cancelledById":null
    })
}

#[test]
fn billing_page_limit_one() -> Result<()> {
    let db = fee_school(false);
    // About 15% VM headroom for the visible currency check and count/sort.
    // Both inspect year candidates, regardless of how few details we return.
    for n in [2, 10, 50, 100] {
        grow(&db, n);
        let req = staff(
            "POST",
            "queries/get-finance-billing-page",
            json!({"schoolId":"eden","academicYearId":"y1","limit":1}),
        )?;
        let (response, cost) = measure(&db, req, "JOIN fee_charges");
        // Tied due dates sort by charge ID. The first synthetic charge is charge10.
        let (id, student, enrollment, class) = if n == 2 {
            ("fee:s1", "s1", "fee:s1", Some("a"))
        } else {
            ("charge10", "audit10", "subscription10", None)
        };
        let expected = expected_charge(id, student, enrollment, class);
        assert_eq!(response?, json!({"total":n,"rows":[expected]}));
        assert_eq!(cost.target_rows.get(), 1);
        cost.check(
            "billing-page-limit-1",
            n,
            Budget {
                calls: 10,
                targeted: 1,
                rows: 13,
                steps: 510 + 42 * n as i32,
            },
        );

        let req = staff(
            "POST",
            "queries/get-finance-billing-detail",
            json!({"schoolId":"eden","academicYearId":"y1","chargeId":"fee:s1"}),
        )?;
        let (detail, cost) = measure(&db, req, "JOIN fee_charges");
        assert_eq!(
            detail?,
            expected_charge("fee:s1", "s1", "fee:s1", Some("a"))
        );
        assert_eq!(cost.target_rows.get(), 1);
        // Only the visible currency check grows with the ledger. Allow
        // about 15% above the measured 475 + 6 steps per charged student.
        cost.check(
            "billing-detail",
            n,
            Budget {
                calls: 10,
                targeted: 1,
                rows: 13,
                steps: 545 + 7 * n as i32,
            },
        );
    }
    Ok(())
}

#[test]
fn billing_deep_offset_and_distinct_unicode_candidates() -> Result<()> {
    let mut db = fee_school(false);
    for n in [2, 10, 50, 100] {
        grow(&db, n);
        db.execute_batch(
            "UPDATE fee_charges SET doc=json_set(doc,'$.label',printf('ÉCOLE %03d',rowid))",
        )
        .unwrap();
        let first = post(
            &mut db,
            "queries/get-finance-billing-detail",
            json!({
                "schoolId":"eden","academicYearId":"y1","chargeId":"fee:s1"
            }),
        )?;
        let req = staff(
            "POST",
            "queries/get-finance-billing-page",
            json!({
                "schoolId":"eden","academicYearId":"y1","limit":1,"search":"école 001"
            }),
        )?;
        let (response, cost) = measure(&db, req, "WITH finance_matches");
        assert_eq!(response?, json!({"total":1,"rows":[first]}));
        cost.check_bytes("billing-unicode-labels", n, 4688);
        assert_eq!(cost.target_rows.get(), 1);
        cost.check(
            "billing-unicode-labels",
            n,
            Budget {
                calls: 10,
                targeted: 1,
                rows: 13,
                steps: 552 + 29 * n as i32,
            },
        );
        for offset in [n - 2, n + 1] {
            let req = staff(
                "POST",
                "queries/get-finance-billing-page",
                json!({
                    "schoolId":"eden","academicYearId":"y1","limit":1,"offset":offset
                }),
            )?;
            let (response, cost) = measure(&db, req, "JOIN fee_charges");
            let rows = if offset < n { vec![&first] } else { vec![] };
            assert_eq!(response?, json!({"total":n,"rows":rows}));
            assert_eq!(cost.target_rows.get(), rows.len());
            cost.check(
                "billing-deep",
                n,
                Budget {
                    calls: 10,
                    targeted: 1,
                    rows: 13,
                    steps: 510 + 44 * n as i32,
                },
            );
        }
    }
    Ok(())
}
