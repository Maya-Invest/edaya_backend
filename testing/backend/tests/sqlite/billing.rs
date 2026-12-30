use super::*;

fn billing_tick(db: &mut Database) -> Result<bool> {
    edaya_foundation::atomic(db, |tx| {
        let repo = Store::open(FixtureSql(tx), &SchoolId::new("eden")?)?;
        let more = edaya_school::services::finance::advance(
            &repo,
            "2026-09-01T08:31:00Z".parse().unwrap(),
        )?;
        Ok(more)
    })
}

fn receipt_cmd(id: &str) -> Value {
    json!({"id":id,"method":"cash","amount":400,"studentId":"s1","academicYearId":"y1","paymentDate":"2026-09-01","allocation":{"mode":"fifo"}})
}

#[edaya_foundation::scenario]
fn payment_list_orders_amount_before_limiting_results() {
    let mut db = fee_school(false);
    for i in 1..=100 {
        let mut receipt = receipt_cmd(&format!("r{i}"));
        receipt["amount"] = json!(400 + i);
        post(&mut db, "commands/record-payment", receipt).unwrap();
    }

    for (direction, amount, id) in [("asc", 401, "r1"), ("desc", 500, "r100")] {
        let query = json!({"$orderBy":[{"field":"amount","direction":direction}],"$limit":1});
        let page = post(&mut db, "entities/payments/list", query.clone()).unwrap();
        assert_eq!(page.as_array().unwrap().len(), 1);
        assert_eq!(page[0]["amount"], amount, "{direction}");
        assert_eq!(page[0]["id"], id);
        assert_eq!(
            post(&mut db, "entities/payments/one", query).unwrap(),
            page[0],
            "{direction}"
        );
        edaya_foundation::observe(
            json!({"direction":direction,"id":page[0]["id"],"amount":page[0]["amount"]}),
        );
    }
}

fn payment_ids(db: &mut Database, query: Value) -> Vec<String> {
    let rows = post(db, "entities/payments/list", query).unwrap();
    rows.as_array()
        .unwrap()
        .iter()
        .map(|row| row["id"].as_str().unwrap().to_owned())
        .collect()
}

#[edaya_foundation::scenario]
fn payment_list_respects_secondary_order_and_pages_through_ties() {
    let mut db = fee_school(false);
    for (id, amount, date) in [
        ("2", 10, "2026-08-01"),
        ("11", 2, "2026-09-01"),
        ("30", 10, "2026-09-01"),
        ("10", 10, "2026-08-01"),
    ] {
        let mut receipt = receipt_cmd(id);
        receipt["amount"] = json!(amount);
        receipt["paymentDate"] = json!(date);
        post(&mut db, "commands/record-payment", receipt).unwrap();
    }
    assert_eq!(payment_ids(&mut db, json!({})), ["10", "11", "2", "30"]);
    let by_id = json!({"$orderBy":[{"field":"id","direction":"desc"}]});
    assert_eq!(payment_ids(&mut db, by_id), ["30", "2", "11", "10"]);

    for (direction, expected) in [
        ("asc", ["11", "30", "10", "2"]),
        ("desc", ["30", "10", "2", "11"]),
    ] {
        let order = json!([
            {"field":"amount","direction":direction},
            {"field":"paymentDate","direction":"desc"}
        ]);
        let full = payment_ids(&mut db, json!({"$orderBy":order}));
        assert_eq!(full, expected);
        for offset in [0, 2] {
            let query = json!({"$orderBy":order,"$limit":2,"$offset":offset});
            let page = payment_ids(&mut db, query.clone());
            assert_eq!(page, full[offset..offset + 2]);
            assert_eq!(
                post(&mut db, "entities/payments/count", query).unwrap(),
                json!({"count":4})
            );
            edaya_foundation::observe(json!({"direction":direction,"offset":offset,"ids":page}));
        }
    }
}

#[edaya_foundation::scenario]
fn payment_list_only_orders_visible_receipts_and_keeps_query_validation() {
    let mut db = fee_school(false);
    for (id, student, amount) in [
        ("small", "s1", 2),
        ("large", "s1", 10),
        ("outside", "s2", 20),
    ] {
        let mut receipt = receipt_cmd(id);
        receipt["studentId"] = json!(student);
        receipt["amount"] = json!(amount);
        post(&mut db, "commands/record-payment", receipt).unwrap();
    }
    let query = json!({"$orderBy":[{"field":"amount","direction":"desc"}],"$limit":1});
    assert_eq!(payment_ids(&mut db, query.clone()), ["outside"]);
    restrict_payment_read_to_class_a(&db);
    assert_eq!(payment_ids(&mut db, query.clone()), ["large"]);
    assert_eq!(
        post(&mut db, "entities/payments/count", query).unwrap(),
        json!({"count":2})
    );

    for invalid in [
        json!({"$orderBy":[{"field":"unsupported","direction":"asc"}]}),
        json!({"amount":{"$eq":10}}),
    ] {
        assert_eq!(
            post(&mut db, "entities/payments/list", invalid),
            Err(Error::Invalid("Invalid entity query"))
        );
    }
}

fn recent_payments(db: &mut Database, date: Option<&str>) -> (u64, u64) {
    let mut query = json!({"schoolId":"eden","academicYearId":"y1"});
    if let Some(date) = date {
        query["referenceDate"] = json!(date);
    }
    let result = post(db, "queries/get-school-overview", query).unwrap();
    let finance = &result["areaHealth"]["finance"];
    (
        finance["recentPaymentCount"].as_u64().unwrap(),
        finance["recentPaymentAmount"].as_u64().unwrap(),
    )
}

#[edaya_foundation::scenario]
fn overview_counts_seven_complete_utc_payment_dates() {
    let mut db = fee_school(false);
    for (id, date, amount) in [
        ("before", "2026-08-25T23:59:59.999Z", 1),
        ("oldest", "2026-08-26T00:00:00.000Z", 2),
        ("abidjan", "2026-09-01T12:00:00.000Z", 10),
        ("toronto", "2026-09-01T16:00:00.000Z", 20),
        ("last", "2026-09-01T23:59:59.999Z", 40),
        ("tomorrow", "2026-09-02T00:00:00.000Z", 80),
        ("later", "2026-09-03T12:00:00.000Z", 100),
    ] {
        let mut receipt = receipt_cmd(id);
        receipt["paymentDate"] = json!(date);
        receipt["amount"] = json!(amount);
        post(&mut db, "commands/record-payment", receipt).unwrap();
    }
    // The default clock is September 1 at 08:30 UTC, before both local noons.
    assert_eq!(recent_payments(&mut db, None), (4, 72));
    assert_eq!(recent_payments(&mut db, Some("2026-09-01")), (4, 72));
    assert_eq!(recent_payments(&mut db, Some("2026-09-02")), (4, 150));
}

#[edaya_foundation::scenario]
fn fee_short_name_changes_are_normalized_and_preserved_when_omitted() {
    let mut db = fee_school(false);
    let command = "commands/update-catalog-service";
    let change = json!({"id":"fee","requestId":"change","shortName":"  Lab   kit  "});
    let changed = post(&mut db, command, change.clone()).unwrap();
    assert_eq!(changed["shortName"], "Lab kit");
    assert_eq!(post(&mut db, command, change).unwrap(), changed);
    let invalid = json!({"id":"fee","requestId":"blank","shortName":" "});
    assert!(matches!(
        post(&mut db, command, invalid),
        Err(Error::Invalid(_))
    ));
    let rename = json!({"id":"fee","requestId":"rename","name":"Lab supplies"});
    let renamed = post(&mut db, command, rename).unwrap();
    assert_eq!(renamed["name"], "Lab supplies");
    assert_eq!(renamed["shortName"], "Lab kit");
}

#[edaya_foundation::scenario]
fn finance_preserves_ledger_and_home_totals_on_rollback_reversal_and_replay() {
    let mut db = fee_school(false);
    db.execute_batch("CREATE TRIGGER stop_receipt BEFORE INSERT ON command_audit WHEN new.action='recordPayment' BEGIN SELECT RAISE(ABORT,'stop'); END;").unwrap();
    let command = "commands/record-payment";
    let mut pay = receipt_cmd("r");
    // Toronto noon, later than the dashboard request at 08:30 UTC.
    pay["paymentDate"] = json!("2026-09-01T16:00:00.000Z");
    assert_eq!(post(&mut db, command, pay.clone()), Err(Error::Storage));
    for table in [
        "fee_entries",
        "fee_payments",
        "fee_accounts",
        "dashboard_receipts",
        "fee_allocations",
    ] {
        assert_eq!(count_rows(&db, table), 0)
    }
    assert_eq!(count_rows(&db, "dashboard_dues"), 4);
    db.execute_batch("DROP TRIGGER stop_receipt").unwrap();
    let paid = post(&mut db, command, pay.clone()).unwrap();
    assert_eq!(post(&mut db, command, pay.clone()).unwrap(), paid);
    assert_eq!(recent_payments(&mut db, None), (1, 400));
    assert_eq!(count_rows(&db, "fee_entries"), 2);
    assert_eq!(count_rows(&db, "dashboard_receipts"), 1);
    let summary = "guardian/fees/summary";
    let scope = json!({"academicYearId":"y1","studentId":"s1"});
    let balances = family_read(&db, summary, scope.clone(), "y1").unwrap();
    assert_eq!(balances["outstanding"], 101);
    assert_eq!(balances["overdue"], 0);
    let reversal = "commands/reverse-payment";
    let bad = json!({"paymentId":"r"});
    assert!(matches!(
        post(&mut db, reversal, bad),
        Err(Error::Conflict("PAYMENT_REVERSAL_INSUFFICIENT_FUNDS", _))
    ));
    let statement = "queries/get-student-account-statement";
    let account = post(&mut db, statement, scope.clone()).unwrap();
    let undo = json!({"paymentId":"r","reverseAllocationIds":[account["allocations"][0]["id"]]});
    let row = post(&mut db, reversal, undo.clone()).unwrap();
    assert_eq!(row["status"], "reversed");
    assert_eq!(post(&mut db, reversal, undo).unwrap(), row);
    assert_eq!(recent_payments(&mut db, None), (0, 0));
    let history = post(&mut db, statement, scope.clone()).unwrap();
    assert_eq!(history["payments"].as_array().unwrap().len(), 1);
    assert_eq!(history["payments"][0]["status"], "reversed");
    assert_eq!(history["payments"][0]["paymentDate"], pay["paymentDate"]);
    assert_eq!(count_rows(&db, "fee_entries"), 4);
    assert_eq!(count_rows(&db, "dashboard_receipts"), 0);
    assert_eq!(count_rows(&db, "dashboard_dues"), 4);
    assert_eq!(
        family_read(&db, summary, scope, "y1").unwrap()["overdue"],
        251
    );
    db.execute_batch("UPDATE school SET doc=json_remove(doc,'$.ownerSubjectId')")
        .unwrap();
    assert_eq!(post(&mut db, command, pay), Err(Error::Forbidden))
}

#[edaya_foundation::scenario]
fn finance_rejects_duplicate_targets_and_other_students_allocations() {
    let mut db = fee_school(false);
    let mut pay = receipt_cmd("r");
    pay["amount"] = json!(1000);
    pay["allocation"] = json!({"mode":"targeted","targets":[{"chargeId":"fee:s1","amount":300},{"chargeId":"fee:s1","amount":202}]});
    assert!(matches!(
        post(&mut db, "commands/record-payment", pay.clone()),
        Err(Error::Conflict("ALLOCATION_EXCEEDS_CHARGE", _))
    ));
    assert_eq!(count_rows(&db, "fee_accounts"), 0);
    pay["allocation"] = json!({"mode":"targeted","targets":[{"chargeId":"fee:s2","amount":100}]});
    assert!(matches!(
        post(&mut db, "commands/record-payment", pay),
        Err(Error::Conflict("CHARGE_STUDENT_MISMATCH", _))
    ));
    assert_eq!(count_rows(&db, "fee_accounts"), 0);
    let pay = receipt_cmd("r");
    post(&mut db, "commands/record-payment", pay.clone()).unwrap();
    let other = json!({"studentId":"s2","id":"other","academicYearId":"y1","method":"cash","paymentDate":"2026-08-01","amount":100});
    post(&mut db, "commands/record-payment", other).unwrap();
    let id: String = db
        .query_row("SELECT id FROM fee_allocations", [], |r| r.get(0))
        .unwrap();
    let undo = json!({"paymentId":"other","reverseAllocationIds":[id]});
    assert_eq!(
        post(&mut db, "commands/reverse-payment", undo),
        Err(Error::Forbidden)
    );
    assert_eq!(count_rows(&db, "fee_entries"), 3);
    restrict_payment_read_to_class_a(&db);
    let scoped = post(
        &mut db,
        "queries/get-finance-billing-page",
        json!({"schoolId":"eden","academicYearId":"y1"}),
    )
    .unwrap();
    assert_eq!(scoped["total"], 1);
    assert_eq!(scoped["rows"][0]["studentId"], "s1");
    assert_eq!(
        post(
            &mut db,
            "queries/get-student-finance-summary",
            json!({"studentId":"s2","academicYearId":"y1"})
        ),
        Err(Error::Forbidden)
    );
}

#[edaya_foundation::scenario]
fn finance_routes_only_schedule_recovery_for_writes() -> Result<()> {
    for path in [
        "commands/get-auto-billing-options",
        "commands/get-fee-auto-billing",
        "queries/get-finance-billing-detail",
        "queries/get-finance-billing-page",
        "queries/get-finance-payments-page",
        "entities/payments/list",
    ] {
        let operation = staff("POST", path, json!({}))?.operation();
        assert!(operation.public && operation.query, "{path}");
        assert_eq!(operation.recovery_ms(true), None, "{path}");
    }
    for (path, billing_wake) in [
        ("commands/retry-auto-billing", Some(2000)),
        ("commands/update-catalog-service", Some(2000)),
        ("commands/record-payment", None),
    ] {
        let operation = staff("POST", path, json!({}))?.operation();
        assert!(operation.public && !operation.query, "{path}");
        assert_eq!(operation.recovery_ms(false), billing_wake, "{path}");
        assert_eq!(operation.recovery_ms(true), Some(200), "{path}");
    }
    Ok(())
}

#[edaya_foundation::scenario]
fn billing_reads_leave_notification_work_for_the_authorized_retry() -> Result<()> {
    use edaya_school::{
        ports::{finance::Finance, notifications::Notifications},
        services::finance,
    };
    let db = school_before_fee_enrollment(true);
    let school = SchoolId::new("eden")?;
    let run = edaya_foundation::atomic(&db, |tx| {
        let repo = Store::open(FixtureSql(tx), &school)?;
        let run = repo.next_run()?.unwrap();
        finance::mark_failed(&repo, &run.id, "2026-09-01T08:30:00Z".parse().unwrap())?;
        tx.execute_batch(
            "INSERT INTO reminder_changes VALUES('calendar.event_reminder','removed')",
        )
        .unwrap();
        Ok(run.id)
    })?;
    let pending = || Store::open(FixtureSql(&db), &school)?.pending_notices();
    let notices = pending()?;
    assert_eq!(notices.len(), 1);
    let options = "commands/get-auto-billing-options";
    let runs = "commands/get-fee-auto-billing";
    let retry = "commands/retry-auto-billing";
    let fee = json!({"catalogServiceId":"fee"});
    let command = json!({"runId":run,"requestId":"retry"});
    let call = |path, body| dispatch_request(&db, staff("POST", path, body)?);

    assert_eq!(call(options, json!({}))?["canConfigureAutomatic"], true);
    assert_eq!(pending()?, notices);
    let failed = call(runs, fee.clone())?;
    assert_eq!(failed["runs"][0]["status"], "failed");
    assert_eq!(failed["runs"][0]["failureCode"], "AUTO_BILLING_FAILED");
    assert_eq!(pending()?, notices);
    assert_eq!(
        call(runs, json!({})),
        Err(Error::Invalid("Missing finance identifier"))
    );

    for (path, body) in [
        (options, json!({})),
        (runs, fee.clone()),
        (retry, command.clone()),
    ] {
        let mut denied = staff("POST", path, body)?;
        denied.actor = Some(ActorId::new("missing")?);
        assert_eq!(dispatch_request(&db, denied), Err(Error::Forbidden));
    }
    assert_eq!(call(runs, fee.clone())?, failed);
    assert_eq!(pending()?, notices);

    assert_eq!(call(retry, command.clone())?, json!({"id":run}));
    assert!(pending()?.is_empty());
    let retried = call(runs, fee.clone())?;
    assert_eq!(retried["runs"][0]["id"], run);
    assert_eq!(retried["runs"][0]["status"], "pending");
    assert!(retried["runs"][0].get("failureCode").is_none());

    restrict_payment_read_to_class_a(&db);
    for (path, body) in [(options, json!({})), (runs, fee), (retry, command)] {
        assert_eq!(call(path, body), Err(Error::Forbidden));
    }
    Ok(())
}

#[edaya_foundation::scenario]
fn finance_automatic_billing_recovers_and_skips_duplicate_candidates() {
    use edaya_school::{ports::finance::Finance, services::finance};
    let mut db = fee_school(true);
    assert_eq!(count_rows(&db, "fee_runs"), 2);
    db.execute_batch("CREATE TRIGGER stop_fee BEFORE INSERT ON fee_charges BEGIN SELECT RAISE(ABORT,'stop');END;").unwrap();
    assert_eq!(billing_tick(&mut db), Err(Error::Storage));
    assert_eq!(count_rows(&db, "fee_enrollments"), 0);
    db.execute_batch("DROP TRIGGER stop_fee").unwrap();
    let repo = Store::open(FixtureSql(&db), &SchoolId::new("eden").unwrap()).unwrap();
    let run = repo.next_run().unwrap().unwrap();
    finance::mark_failed(&repo, &run.id, "2026-09-01T08:31:00Z".parse().unwrap()).unwrap();
    let retry = json!({"requestId":"retry","runId":run.id});
    let path = "commands/retry-auto-billing";
    let accepted = post(&mut db, path, retry.clone()).unwrap();
    assert_eq!(accepted["id"], run.id);
    assert!(billing_tick(&mut db).unwrap());
    assert!(!billing_tick(&mut db).unwrap());
    assert_eq!(post(&mut db, path, retry).unwrap(), accepted);
    assert_eq!(count_rows(&db, "fee_charges"), 1);
    assert_eq!(
        count_rows(&db, "fee_enrollments WHERE doc->>'$.source'='automatic'"),
        1
    );
    assert_eq!(
        count_rows(&db, "fee_runs WHERE doc->>'$.skippedCount'=1"),
        1
    );
    assert_eq!(
        count_rows(&db, "fee_runs WHERE doc->>'$.status'='completed'"),
        2
    );
}

#[edaya_foundation::scenario]
fn placement_status_change_and_automatic_fee_are_atomic_and_idempotent() {
    let mut db = school();
    db.execute_batch(
        "UPDATE school SET doc=json_set(doc,'$.ownerSubjectId','owner','$.financeCurrency','USD')",
    )
    .unwrap();
    post(
        &mut db,
        "commands/configure-placement-status",
        json!({"id":"resident","name":"Resident"}),
    )
    .unwrap();
    let fee = json!({"id":"boarding","name":"Meals","academicYearId":"y1","status":"active","defaultPrice":500,"currency":"USD","billingTerms":{"kind":"one_time","installments":[{"label":"Meals","percentage":100,"dueDate":"2026-09-01"}]},"autoBilling":{"mode":"matching","placementStatusIds":["resident"]}});
    post(&mut db, "commands/create-catalog-service", fee).unwrap();
    enroll(&mut db);
    while billing_tick(&mut db).unwrap() {}
    assert_eq!(count_rows(&db, "fee_charges"), 0);
    let edit = "commands/upsert-student-academic-year-profile";
    let data = json!({"studentId":"s1","academicYearId":"y1","placementStatusId":"resident"});
    db.execute_batch(
        "CREATE TRIGGER fail_run BEFORE INSERT ON fee_runs BEGIN SELECT RAISE(ABORT,'stop');END;",
    )
    .unwrap();
    assert_eq!(post(&mut db, edit, data.clone()), Err(Error::Storage));
    assert_eq!(count_rows(&db, "student_annual_profiles"), 0);
    db.execute_batch("DROP TRIGGER fail_run").unwrap();
    let row = post(&mut db, edit, data.clone()).unwrap();
    assert_eq!(post(&mut db, edit, data).unwrap()["id"], row["id"]);
    assert_eq!(
        count_rows(
            &db,
            "fee_runs WHERE doc->>'$.trigger'='placement_status_changed'"
        ),
        1
    );
    assert!(!billing_tick(&mut db).unwrap());
    assert_eq!(count_rows(&db, "fee_charges"), 1);
    post(
        &mut db,
        "commands/remove-student-academic-year-profile",
        json!({"id":row["id"]}),
    )
    .unwrap();
    assert!(matches!(
        post(
            &mut db,
            "entities/placement-statuses/delete",
            json!({"id":"resident"})
        ),
        Err(Error::Conflict("PLACEMENT_STATUS_IN_USE", _))
    ));
    assert!(!billing_tick(&mut db).unwrap());
    assert_eq!(count_rows(&db, "fee_charges"), 1);
}

#[edaya_foundation::scenario]
fn charge_documents_before_first_receipt_require_canonical_source_and_permission() {
    let mut db = fee_school(false);
    let submit = "commands/request-document-issuance";
    let base = json!({
        "templateKey":"invoice.v1","sourceId":"sya:eden:s1:y1:USD",
        "studentId":"s1","academicYearId":"y1","requestId":"invoice"
    });
    let invoice = post(&mut db, submit, base.clone()).unwrap();
    assert_eq!(invoice["status"], "requested");
    assert_eq!(invoice["studentId"], "s1");
    assert_eq!(post(&mut db, submit, base.clone()).unwrap(), invoice);
    let mut reminder = base.clone();
    reminder["templateKey"] = json!("payment-reminder.v1");
    reminder["requestId"] = json!("reminder");
    assert_eq!(
        post(&mut db, submit, reminder).unwrap()["status"],
        "requested"
    );
    for (key, value) in [
        ("sourceId", "sya:other:s1:y1:USD"),
        ("sourceId", "sya:eden:s1:y1:XOF"),
        ("studentId", "s2"),
        ("academicYearId", "y2"),
        ("templateKey", "account-statement.v1"),
        ("templateKey", "receipt.v1"),
    ] {
        let mut invalid = base.clone();
        invalid["requestId"] = json!(format!("bad-{value}"));
        invalid[key] = json!(value);
        assert!(post(&mut db, submit, invalid).is_err());
    }
    db.execute_batch("UPDATE school SET doc=json_remove(doc,'$.ownerSubjectId')")
        .unwrap();
    let mut denied = base;
    denied["requestId"] = json!("revoked");
    assert_eq!(post(&mut db, submit, denied), Err(Error::Forbidden));
    assert_eq!(count_rows(&db, "fee_accounts"), 0);
    assert_eq!(count_rows(&db, "fee_entries"), 0);
}

#[edaya_foundation::scenario]
fn receipt_frozen_before_reversal_cannot_be_published_afterwards() {
    use edaya_school::{
        ports::documents::Documents,
        services::documents::{claim, finish},
    };
    let mut db = fee_school(false);
    post(&mut db, "commands/record-payment", receipt_cmd("cash")).unwrap();
    let command =
        json!({"id":"paper","requestId":"one","sourceId":"cash","templateKey":"receipt.v1"});
    post(
        &mut db,
        "commands/request-document-issuance",
        command.clone(),
    )
    .unwrap();
    let now = "2026-09-01T08:31:00Z".parse().unwrap();
    let school = SchoolId::new("eden").unwrap();
    let work = claim(&Store::open(FixtureSql(&db), &school).unwrap(), now)
        .unwrap()
        .unwrap();
    let id: String = db
        .query_row("SELECT id FROM fee_allocations", [], |r| r.get(0))
        .unwrap();
    post(
        &mut db,
        "commands/reverse-payment",
        json!({"paymentId":"cash","reverseAllocationIds":[id]}),
    )
    .unwrap();
    let repo = Store::open(FixtureSql(&db), &school).unwrap();
    let mut file = work.file.clone();
    file.size_bytes = 256;
    file.checksum = Some("a".repeat(64));
    assert!(!finish(&repo, work, Ok(file), now).unwrap());
    let failed = repo.packet("paper").unwrap().unwrap();
    assert_eq!(failed.facts.finance.unwrap().payment, Some(400));
    assert_eq!(
        failed.projection.failure_code.as_deref(),
        Some("DOCUMENT_SOURCE_CHANGED")
    );
    assert!(failed.projection.artifact_attachment_id.is_none());
    let replay = post(&mut db, "commands/request-document-issuance", command).unwrap();
    assert_eq!(replay["status"], "failed");
}

#[edaya_foundation::scenario]
fn owner_job_records_only_the_rolled_back_billing_run_then_drains_the_retry() -> Result<()> {
    use edaya_application::jobs::OwnerJob;
    use edaya_school::ports::finance::Finance;
    let mut db = fee_school(true);
    let at = "2026-09-01T08:31:00Z".parse().unwrap();
    let run = Store::open(FixtureSql(&db), &SchoolId::new("eden")?)?
        .next_run()?
        .unwrap();
    db.execute_batch("CREATE TRIGGER stop_fee BEFORE INSERT ON fee_charges BEGIN SELECT RAISE(ABORT,'stop');END;").unwrap();
    assert_eq!(run_job(&db, OwnerJob::Finance, at)?, Some(1000));
    assert_eq!(count_rows(&db, "fee_enrollments"), 0);
    assert_eq!(
        count_rows(&db, "fee_runs WHERE doc->>'$.status'='failed'"),
        1
    );
    db.execute_batch("DROP TRIGGER stop_fee").unwrap();
    let ack = post(
        &mut db,
        "commands/retry-auto-billing",
        json!({"requestId":"retry","runId":run.id}),
    )?;
    assert_eq!(ack["id"], run.id);
    assert_eq!(run_job(&db, OwnerJob::Finance, at)?, Some(1000));
    assert_eq!(run_job(&db, OwnerJob::Finance, at)?, None);
    assert_eq!(run_job(&db, OwnerJob::Finance, at)?, None);
    assert_eq!(count_rows(&db, "fee_charges"), 1);
    assert_eq!(
        count_rows(&db, "fee_runs WHERE doc->>'$.status'='completed'"),
        2
    );
    Ok(())
}

#[edaya_foundation::scenario]
fn ledger_ids_follow_collection_visibility_after_a_transfer() -> Result<()> {
    let mut db = fee_school(false);
    for (id, student, year) in [
        ("moved", "s1", "y1"),
        ("current", "s2", "y1"),
        ("next", "s2", "y2"),
        ("outside", "s3", "y1"),
    ] {
        let mut receipt = receipt_cmd(id);
        receipt["studentId"] = json!(student);
        receipt["academicYearId"] = json!(year);
        post(&mut db, "commands/record-payment", receipt)?;
    }
    copy_class(&db, "parallel", "Other section");
    post(
        &mut db,
        "commands/transfer-student",
        json!({
            "enrollmentId":"e1","nextClassGroupId":"parallel","nextEnrollmentId":"e2",
            "effectiveAt":"2026-10-05T00:00:00Z"
        }),
    )?;
    post(
        &mut db,
        "commands/enroll-student",
        json!({"studentId":"s2","classGroupId":"a","id":"e3"}),
    )?;

    let missing = (404, json!({"message":"Not found"}));
    let forbidden = (
        403,
        json!({"code":"forbidden","message":"Operation is not permitted"}),
    );
    let resources = [
        ("payments", "current"),
        ("student-year-accounts", "sya:eden:s2:y1:USD"),
    ];
    let mut school_rows = vec![];
    for (name, current) in resources {
        let rows = post(&mut db, &format!("entities/{name}/list"), json!({}))?;
        let rows = rows.as_array().unwrap();
        assert_eq!(rows.len(), 4);
        for row in rows {
            let path = format!("entities/{name}/{}", row["id"].as_str().unwrap());
            assert_eq!(request(&mut db, "GET", &path, json!({}))?, *row);
        }
        let path = format!("entities/{name}/{current}");
        let mut other = staff("GET", &path, json!({}))?;
        let repo = Store::open(FixtureSql(&db), &other.school)?;
        other.school = SchoolId::new("another")?;
        let result = dispatch(&repo, other, "2026-09-01T08:30:00Z".parse().unwrap());
        assert_eq!(edaya_http::response(result), forbidden);
        school_rows.push(rows.clone());
    }

    restrict_payment_read_to_class_a(&db);
    for ((name, current), all) in resources.into_iter().zip(school_rows) {
        let rows = post(&mut db, &format!("entities/{name}/list"), json!({}))?;
        assert_eq!(rows.as_array().unwrap().len(), 1);
        assert_eq!(rows[0]["id"], current);
        for row in all {
            let id = row["id"].as_str().unwrap();
            let path = format!("entities/{name}/{}", id.replace(':', "%3A"));
            let response = edaya_http::response(request(&mut db, "GET", &path, json!({})));
            if id == current {
                assert_eq!(row, rows[0]);
                assert_eq!(response, (200, row));
            } else {
                assert_eq!(response, missing, "{path}");
            }
        }
        let path = format!("entities/{name}/absent");
        assert_eq!(
            edaya_http::response(request(&mut db, "GET", &path, json!({}))),
            missing
        );
    }

    db.execute_batch(
        "UPDATE profiles SET doc=json_set(doc,'$.grants',json('[]')) WHERE kind='staff'",
    )
    .unwrap();
    for (name, current) in resources {
        for id in [current, "absent", "%FF"] {
            let path = format!("entities/{name}/{id}");
            assert_eq!(
                edaya_http::response(request(&mut db, "GET", &path, json!({}))),
                forbidden
            );
        }
    }
    Ok(())
}

mod pages;
mod payment_pages;

fn page_context(
    repo: &impl edaya_school::ports::access::Profiles,
) -> Result<(edaya_school::services::Session, finance::Filter, Instant)> {
    let at = "2026-09-01T08:30:00Z".parse().unwrap();
    let school_id = SchoolId::new("eden")?;
    let session = edaya_school::services::current_session(
        repo,
        &school_id,
        &Principal {
            subject: SubjectId::new("owner")?,
            assurance: Assurance::Verified,
            teacher_scope: None,
        },
        Default::default(),
        at,
    )?;
    let filter = finance::Filter {
        school_id,
        academic_year_id: Some(YearId::new("y1")?),
        student_id: Some(StudentId::new("s1")?),
        payment_id: None,
        fee_id: None,
        charge_id: None,
        class_group_id: None,
        due_from: None,
        due_to: None,
        search: None,
        status: None,
        due: None,
        sort: None,
        direction: None,
        offset: None,
        limit: None,
    };
    Ok((session, filter, at))
}
