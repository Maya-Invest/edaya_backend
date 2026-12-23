use super::*;

#[edaya_foundation::scenario]
fn admin_reports_distinct_active_schools_and_utc_cohort() {
    let db = platform_db();
    db.execute_batch("
        INSERT INTO daily_usage VALUES
         ('eden','2026-10-25','human',22),('eden','2026-10-30','human',54),('other','2026-10-02','human',5),
         ('paused','2026-10-01','human',1),('eden','2026-10-01','machine',43),('eden','2026-10-02','machine',11);
        INSERT INTO invitation_cohort VALUES
         ('a','2026-10-02T00:00:00.000Z','consumed','eden'),
         ('b','2026-10-31T08:30:00.000Z','open',null),
         ('c','2026-10-31T08:30:00.001Z','open',null);
        INSERT INTO support_cases(id,status) VALUES('a','open'),('b','closed');
        INSERT INTO platform_jobs(id,school,status,version,kind,failure_code) VALUES
         ('a','eden','failed',1,'document.render',null),
         ('b','eden','failed',1,'document.render','DELIVERY_UNCERTAIN'),
         ('c','paused','failed',1,'document.render',null);
    ").unwrap();
    let result = platform_call(&db, "admin", "metrics/overview", json!({})).unwrap();
    assert_eq!(
        result["metrics"],
        json!({
          "schools":3,"coverageStart":"2026-10-01","humanActive7":1,"humanActive30":2,"machineRequests30":11,
          "timeZone":"UTC","asOf":"2026-10-31T08:30:00.000Z",
          "invitationCohort":{"from":"2026-10-02T00:00:00.000Z","to":"2026-10-31T08:30:00.000Z","issued":2,"converted":1,"onboardingCompleted":1}
        })
    );
    assert_eq!(
        result["attention"],
        json!({"schools":1,"jobs":null,"support":null})
    );
    db.execute("UPDATE operators SET doc=json_set(doc,'$.permissions',json('[\"PLATFORM_OPERATIONS_READ\",\"PLATFORM_SUPPORT_READ\"]')) WHERE subject='admin'",[]).unwrap();
    assert_eq!(
        platform_call(&db, "admin", "metrics/attention", json!({})).unwrap(),
        json!({"schools":null,"jobs":1,"support":1})
    );
    assert_eq!(
        platform_call(&db, "admin", "metrics/overview", json!({})),
        Err(Error::Forbidden)
    );
    assert_eq!(
        platform_call(&db, "admin", "schools/list", json!({})),
        Err(Error::Forbidden)
    );
}

#[edaya_foundation::scenario]
fn platform_trend_zero_fills_dates_and_audits_authorized_reads() {
    let db = platform_db();
    db.execute_batch(
        "INSERT INTO delivery_summary VALUES ('a','2026-10-25T00:00:00.000Z',1,0,1),
        ('b','2026-10-25T10:00:00.000Z',0,1,0),('c','2026-10-24T23:59:59.999Z',0,1,0);",
    )
    .unwrap();
    let route = "metrics/deliveries";
    assert_eq!(
        platform_call(&db, "limited", route, json!({"days":7})),
        Err(Error::Forbidden)
    );
    let result = platform_call(&db, "admin", route, json!({"days":7})).unwrap();
    assert_eq!(
        result["daily"][0],
        json!({"date":"2026-10-25","total":2,"failed":1,"uncertain":1,"summaryOnly":1})
    );
    assert_eq!(result["daily"][6]["total"], 0);
    let audit: (i64, i64) = db
        .query_row(
            "SELECT count(*),sum(result_count) FROM inspection_reads",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(audit, (1, 2))
}

#[edaya_foundation::scenario]
fn operator_changes_recheck_access_and_revoke_support_atomically() {
    let db = platform_db();
    db.execute(
        "INSERT INTO support_grants(id,operator_id) VALUES ('grant','op-limited')",
        [],
    )
    .unwrap();
    let edit = json!({"id":"op-limited","active":false,"revision":1,"requestId":"manage-1",
        "permissions":["PLATFORM_SCHOOL_READ"],"reason":"End temporary assignment"});
    let change = |db: &Database, body: Value| platform_call(db, "admin", "operators/update", body);
    db.execute_batch("CREATE TEMP TRIGGER reject_audit BEFORE INSERT ON administration_changes BEGIN SELECT RAISE(ABORT,'failed audit'); END;").unwrap();
    {
        assert_eq!(
            edaya_foundation::atomic(&db, |tx| change(tx, edit.clone())),
            Err(Error::Storage)
        );
    }
    let count = |db: &Database, sql| {
        db.query_row::<i64, _, _>(sql, [], |row| row.get(0))
            .unwrap()
    };
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM support_grants WHERE revoked_at IS NULL"
        ),
        1
    );
    db.execute_batch("DROP TRIGGER reject_audit").unwrap();
    let first = change(&db, edit.clone()).unwrap();
    assert_eq!(first["revision"], 2);
    assert_eq!(change(&db, edit.clone()).unwrap(), first);
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM support_grants WHERE revoked_at IS NULL"
        ),
        0
    );
    assert_eq!(count(&db, "SELECT count(*) FROM administration_changes"), 1);
    let mut conflicting = edit.clone();
    conflicting["active"] = json!(true);
    assert!(matches!(
        change(&db, conflicting),
        Err(Error::Conflict("COMMAND_REPLAY_CONFLICT", _))
    ));
    db.execute(
        "UPDATE operators SET doc=json_set(doc,'$.permissions',json('[]')) WHERE subject='admin'",
        [],
    )
    .unwrap();
    assert_eq!(change(&db, edit), Err(Error::Forbidden));
}

#[edaya_foundation::scenario]
fn admin_retry_and_audit_rollback_together() {
    let count = |db: &Database, sql: &str| db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    let mut db = platform_db();
    db.execute_batch("INSERT INTO platform_jobs(id,school,status,version,kind,failure_code,attempts,updated_at)
        VALUES('queued','eden','failed',1,'grading.recalculate','TIMEOUT',2,'2026-10-30T12:00:00.000Z');
        CREATE TEMP TRIGGER refuse_audit BEFORE INSERT ON platform_audit BEGIN SELECT RAISE(ABORT,'audit fault'); END;").unwrap();
    let retry = json!({"schoolId":"eden","id":"queued","requestId":"requeue","reason":"Recompute the scores","updatedAt":"2026-10-30T12:00:00.000Z"});
    let execute = |db: &mut Database| -> Result<Value> {
        edaya_foundation::atomic(db, |tx| {
            let r = platform_call(tx, "auditor", "operations/retry", retry.clone())?;
            Ok(r)
        })
    };
    assert_eq!(execute(&mut db), Err(Error::Storage));
    let available =
        platform_call(&db, "auditor", "operations/list", json!({"retryable":true})).unwrap();
    assert_eq!(available["items"][0]["attempts"], 2);
    db.execute_batch("DROP TRIGGER refuse_audit;").unwrap();
    assert_eq!(execute(&mut db).unwrap(), json!({"accepted":true}));
    assert_eq!(execute(&mut db).unwrap(), json!({"accepted":true}));
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM platform_jobs WHERE status='pending' AND attempts=0 AND failure_code IS NULL"
        ),
        1
    );
    assert_eq!(count(&db, "SELECT count(*) FROM platform_audit"), 1);
}

#[edaya_foundation::scenario]
fn platform_cannot_inspect_delivery_without_an_audit_record() {
    let count = |db: &Database, sql: &str| db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    let db = platform_db();
    let msg = json!({"id":"retained","schoolId":"eden","title":"Summary","body":"Contents","subjectId":"owner",
      "createdAt":"2026-10-30T00:00:00.000Z","updatedAt":"2026-10-30T00:00:00.000Z"});
    db.execute(
        "INSERT INTO message_deliveries(doc) VALUES(?)",
        [msg.to_string()],
    )
    .unwrap();
    let q = json!({"schoolId":"eden","deliveryId":"retained"});
    let inspect = || platform_call(&db, "admin", "notification-deliveries/inspect", q.clone());
    db.execute_batch("CREATE TEMP TRIGGER refuse_read_audit BEFORE INSERT ON delivery_reads BEGIN SELECT RAISE(ABORT,'read audit unavailable'); END;").unwrap();
    assert!(matches!(inspect(), Err(Error::Storage)));
    assert!(matches!(
        platform_call(&db, "admin", "notification-deliveries/list", json!({})),
        Err(Error::Storage)
    ));
    db.execute_batch("DROP TRIGGER refuse_read_audit;").unwrap();
    assert!(matches!(
        platform_call(&db, "limited", "notification-deliveries/inspect", q.clone()),
        Err(Error::Forbidden)
    ));
    let result = inspect().unwrap();
    assert_eq!(result["detail"], "summary_only");
    assert_eq!(result["contactsMasked"], true);
    assert!(result.get("job").is_none());
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM delivery_reads WHERE delivery='retained' AND school='eden' AND actor='op-admin' AND subject='admin' AND result_count=1"
        ),
        1
    );
}

#[edaya_foundation::scenario]
fn time_limited_support_rechecks_ownership_and_expiry_after_reading_school_data() {
    let db = platform_db();
    let create=platform_call(&db,"auditor","support/create",json!({"schoolId":"eden","requestId":"create","subject":"Schedule","description":"Needs help"})).unwrap();
    let granted=platform_call(&db,"auditor","support/request-access",json!({"caseId":create["id"],"minutes":1,"requestId":"request","actions":["school.summary"]})).unwrap();
    let decide = |school: &str, subject: &str| {
        let manager =
            json!({"subject":subject,"schoolId":school,"staffId":"staff-id","configure":true});
        let command =
            json!({"id":granted["id"],"requestId":"approve","decision":"approve","revision":1});
        let repo = edaya_sqlite::platform::PlatformStore::new(FixtureSql(&db));
        let req = edaya_http::platform::PlatformRequest {
            method: "POST".into(),
            path: "internal-school-support".into(),
            principal: Principal {
                subject: SubjectId::new(subject).unwrap(),
                assurance: Assurance::Verified,
                teacher_scope: None,
            },
            body: json!([manager, "decide-access", command]),
        };
        edaya_http::platform::dispatch(&repo, req, "2026-10-31T08:30:01Z".parse().unwrap())
    };
    assert!(matches!(decide("other", "owner"), Err(Error::Forbidden)));
    assert!(matches!(decide("eden", "different"), Err(Error::Forbidden)));
    assert_eq!(decide("eden", "owner").unwrap()["status"], "approved");
    let q = json!({"grantId":granted["id"],"requestId":"read","action":"school.summary"});
    let permit = platform_call(&db, "auditor", "support/read", q.clone()).unwrap();
    assert_eq!(permit["school"], "eden");
    let finish = |when: &str| {
        let repo = edaya_sqlite::platform::PlatformStore::new(FixtureSql(&db));
        let req = edaya_http::platform::PlatformRequest {
            method: "POST".into(),
            path: "internal-finish-support".into(),
            principal: Principal {
                subject: SubjectId::new("auditor").unwrap(),
                assurance: Assurance::Verified,
                teacher_scope: None,
            },
            body: json!([q, "Summary"]),
        };
        edaya_http::platform::dispatch(&repo, req, when.parse().unwrap())
    };
    assert!(matches!(
        finish("2026-10-31T08:31:00Z"),
        Err(Error::Forbidden)
    ));
    db.execute_batch(
        "UPDATE tenants SET doc=json_set(doc,'$.ownerSubjectId','changed') WHERE id='eden';",
    )
    .unwrap();
    assert!(matches!(
        finish("2026-10-31T08:30:59Z"),
        Err(Error::Forbidden)
    ));
    let count: i64 = db
        .query_row(
            "SELECT count(*) FROM platform_audit WHERE action='support.access.read'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 0);
}

#[edaya_foundation::scenario]
fn clean_platform_bootstrap_is_explicit_once_and_preserves_revocation() {
    let db = Database::open_in_memory().unwrap();
    db.execute_batch(edaya_sqlite::platform::SCHEMA).unwrap();
    let time: Instant = "2026-10-31T08:00:00Z".parse().unwrap();
    let setup = |value| edaya_sqlite::platform::bootstrap(&FixtureSql(&db), value, time);
    setup(None).unwrap();
    let settings = |user| platform_call(&db, user, "settings/get", json!({}));
    assert_eq!(settings("admin"), Err(Error::Unauthorized));
    assert_eq!(
        setup(Some(
            r#"{"email":"admin@example.test","subjectId":"root","permissions":[]}"#
        )),
        Err(Error::Storage)
    );
    let binding = Some(r#"{"email":"Admin@Example.Test","subjectId":"root"}"#);
    setup(binding).unwrap();
    let initial = settings("root").unwrap();
    assert_eq!(initial["profilePhotoMaxBytes"], 1048576);
    assert_eq!(initial["revision"], 1);
    assert_eq!(initial["accountInvitationTtlDays"], 7);
    assert_eq!(
        platform_call(&db, "root", "metrics/get", json!({})).unwrap()["schools"],
        0
    );
    db.execute_batch("UPDATE system_settings SET doc=json_set(doc,'$.revision',5); UPDATE operators SET doc=json_set(doc,'$.isActive',json('false'))").unwrap();
    setup(binding).unwrap();
    setup(Some(
        r#"{"email":"other@example.test","subjectId":"second"}"#,
    ))
    .unwrap();
    // Verified sign-ins use the second private initialization path.
    for (subject, email) in [
        ("root", "admin@example.test"),
        ("third", "third@example.test"),
    ] {
        edaya_sqlite::platform::bootstrap_verified(
            &FixtureSql(&db),
            &json!({"email":email,"subjectId":subject}).to_string(),
            time,
        )
        .unwrap();
        assert_eq!(settings(subject), Err(Error::Unauthorized));
    }
    assert_eq!(settings("root"), Err(Error::Unauthorized));
    assert_eq!(settings("second"), Err(Error::Unauthorized));
    assert_eq!(
        db.query_row(
            "SELECT doc->>'$.revision' FROM system_settings",
            [],
            |row| row.get::<_, i64>(0)
        )
        .unwrap(),
        5
    );
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM platform_audit WHERE actor='bootstrap'",
            [],
            |row| row.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
}

#[edaya_foundation::scenario]
fn inspection_binds_school_recipient_source_and_inclusive_dates() -> Result<()> {
    let db = platform_db();
    let stamp = "2026-10-30T12:00:00.000Z";
    for (id, school) in [("a", "eden"), ("b", "eden"), ("c", "other")] {
        let message = json!({
            "id":id, "schoolId":school, "subjectId":"owner", "title":"Summary", "body":"Private",
            "createdAt":stamp, "updatedAt":stamp, "announcementId":"notice",
            "recipientKind":"guardian", "recipientId":"parent", "eventKey":"announcement.published",
            "sourceKey":"parent's notice"
        });
        db.execute(
            "INSERT INTO message_deliveries(doc) VALUES(?)",
            [message.to_string()],
        )
        .unwrap();
    }
    let list = |query| platform_call(&db, "admin", "notification-deliveries/list", query);
    let query = json!({
        "schoolId":"eden","recipientId":"parent","recipientKind":"guardian",
        "announcementId":"notice","sourceKey":"parent's notice","eventKey":"announcement.published",
        "from":stamp,"to":stamp,"limit":1
    });
    let page = list(query.clone())?;
    assert_eq!(page["items"][0]["id"], "b");
    assert_eq!(page["items"][0]["detail"], "summary_only");
    assert!(page["items"][0].get("body").is_none());
    assert_eq!(page["nextOffset"], 1);
    let mut next = query.clone();
    next["offset"] = page["nextOffset"].clone();
    assert_eq!(list(next)?["items"][0]["id"], "a");
    for (key, value) in [
        ("schoolId", "unrelated"),
        ("recipientId", "unknown"),
        ("recipientKind", "staff"),
        ("announcementId", "wrong"),
        ("sourceKey", "wrong"),
        ("eventKey", "wrong"),
        ("from", "2026-10-30T12:00:01Z"),
        ("to", "2026-10-30T11:59:59Z"),
    ] {
        let mut filter = query.clone();
        filter[key] = json!(value);
        assert_eq!(list(filter)?["items"], json!([]), "{key}");
    }
    assert_eq!(list(json!({}))?["items"].as_array().unwrap().len(), 3);
    Ok(())
}
