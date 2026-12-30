use super::*;

#[edaya_foundation::scenario]
fn enrollment_replays_before_and_after_billing_schedule_only_one_run() -> Result<()> {
    use edaya_application::jobs::OwnerJob;
    let mut db = school_before_fee_enrollment(true);
    let place = |db: &mut Database| {
        post(
            db,
            "commands/enroll-student",
            json!({"studentId":"s1","classGroupId":"a","id":"e1"}),
        )
    };
    let counts = |db: &Database| {
        [
            count_rows(db, "enrollments"),
            count_rows(db, "fee_runs WHERE doc->>'$.trigger'='enrollment_changed'"),
            count_rows(db, "fee_enrollments"),
            count_rows(db, "fee_charges"),
        ]
    };
    let first = place(&mut db)?;
    assert_eq!(first["id"], "e1");
    assert_eq!(counts(&db), [1, 1, 0, 0]);
    for _ in 0..2 {
        assert_eq!(place(&mut db)?, first);
    }
    assert_eq!(counts(&db), [1, 1, 0, 0]);
    let at = "2026-09-01T08:31:00Z".parse().unwrap();
    // The catalog change and the placement each scheduled one run.
    assert_eq!(run_job(&db, OwnerJob::Finance, at)?, Some(1000));
    assert_eq!(run_job(&db, OwnerJob::Finance, at)?, None);
    assert_eq!(counts(&db), [1, 1, 1, 1]);
    for _ in 0..2 {
        assert_eq!(place(&mut db)?, first);
    }
    assert_eq!(counts(&db), [1, 1, 1, 1]);
    Ok(())
}

#[edaya_foundation::scenario]
fn enrollment_replay_requires_the_current_management_grant() {
    let mut db = school_before_fee_enrollment(true);
    db.execute_batch("UPDATE school SET doc=json_remove(doc,'$.ownerSubjectId')")
        .unwrap();
    enroll(&mut db);
    db.execute_batch(
        "UPDATE profiles SET doc=json_remove(doc,(
            SELECT fullkey FROM json_each(doc,'$.grants')
            WHERE value->>'$.permission'='ENROLLMENT_MANAGE'
        )) WHERE actor='staff-id';",
    )
    .unwrap();
    assert_eq!(
        post(
            &mut db,
            "commands/enroll-student",
            json!({"studentId":"s1","classGroupId":"a","id":"e1"})
        ),
        Err(Error::Forbidden)
    );
    assert_eq!(
        count_rows(&db, "fee_runs WHERE doc->>'$.trigger'='enrollment_changed'"),
        1
    );
}

#[edaya_foundation::scenario]
fn transfers_require_acknowledgement_and_carry_eligible_period_choices() {
    let mut db = school();
    setup_subjects(&db);
    enroll(&mut db);
    choose_subject(&db, "math", "e1");
    choose_subject(&db, "music", "e1");
    let cmd = "commands/transfer-student";
    let mut input = json!({"enrollmentId":"e1","nextClassGroupId":"parallel","nextEnrollmentId":"e2","effectiveAt":"2026-10-05T00:00:00Z"});
    let Err(Error::DroppedSubjects(unavailable)) = post(&mut db, cmd, input.clone()) else {
        panic!("missing acknowledgement")
    };
    assert_eq!(unavailable.len(), 1);
    assert_eq!(unavailable[0].subject_id.as_str(), "math");
    assert_eq!(
        post(&mut db, "entities/enrollments/one", json!({"id":"e1"})).unwrap()["status"],
        "active"
    );
    input["acknowledgedDroppedSubjectIds"] = json!(["math"]);
    post(&mut db, cmd, input).unwrap();
    let get = |offering: &str| -> Value {
        let doc: String = db
            .query_row(
                "SELECT doc FROM subject_enrollments WHERE offering=?",
                [offering],
                |r| r.get(0),
            )
            .unwrap();
        serde_json::from_str(&doc).unwrap()
    };
    let instant = "2026-10-05T00:00:00.000Z";
    assert_eq!(get("art")["endedAt"], instant);
    assert_eq!(get("music")["endedAt"], instant);
    assert_eq!(get("math")["endedAt"], instant);
    assert_eq!(get("art-next")["source"], "automatic");
    let next = get("music-next");
    assert_eq!(next["studentClassEnrollmentId"], "e2");
    assert_eq!(next["periods"][0]["activatedAt"], instant);
    assert_eq!(next["enrolledAt"], instant);
    assert_eq!(next["endedAt"], "2027-09-01T00:00:00.000Z");
}

#[edaya_foundation::scenario]
fn graduation_rolls_back_class_and_subject_closures_when_status_write_fails() {
    let mut db = school();
    setup_subjects(&db);
    enroll(&mut db);
    db.execute_batch("CREATE TEMP TRIGGER reject_graduation BEFORE UPDATE ON students BEGIN SELECT RAISE(ABORT,'failure'); END;").unwrap();
    let input = json!({"enrollmentId":"e1","effectiveAt":"2026-10-01T00:00:00Z"});
    assert_eq!(
        post(&mut db, "commands/graduate-student", input),
        Err(Error::Storage)
    );
    assert_eq!(
        post(&mut db, "entities/enrollments/one", json!({"id":"e1"})).unwrap()["status"],
        "active"
    );
    let end: String = db
        .query_row(
            "SELECT doc->>'$.endedAt' FROM subject_enrollments WHERE offering='art'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(end, "2027-09-01T00:00:00.000Z");
}

#[edaya_foundation::scenario]
fn discipline_uses_the_session_school_and_rejects_a_conflicting_school() {
    let mut db = school();
    db.execute_batch("UPDATE school SET doc=json_set(doc,'$.ownerSubjectId','owner')")
        .unwrap();
    let cmd = "commands/configure-academic-discipline";
    let mut payload = json!({"id":"d1","schoolId":"other","name":"Mathematics","shortName":"Math","isActive":true});
    assert_eq!(post(&mut db, cmd, payload.clone()), Err(Error::Forbidden));
    payload["schoolId"] = json!("eden");
    assert_eq!(post(&mut db, cmd, payload).unwrap()["schoolId"], "eden");
}

#[edaya_foundation::scenario]
fn staff_note_and_health_grants_are_filtered_before_paging_and_counting() {
    let mut db = school();
    enroll(&mut db);
    db.execute(
        "UPDATE school SET doc=json_set(doc,'$.ownerSubjectId','owner')",
        [],
    )
    .unwrap();
    for (id, student, visibility) in [
        ("1", "s1", "admin_only"),
        ("2", "s2", "staff"),
        ("3", "s1", "staff"),
    ] {
        post(
            &mut db,
            "commands/create-student-note",
            json!({"id":id,"studentId":student,"visibility":visibility,"body":"Memo"}),
        )
        .unwrap();
        post(
            &mut db,
            "commands/upsert-student-health-profile",
            json!({"id":student,"studentId":student,"allergies":"Example"}),
        )
        .unwrap();
    }
    db.execute(
        "UPDATE school SET doc=json_remove(doc,'$.ownerSubjectId')",
        [],
    )
    .unwrap();
    let grants=["STUDENT_READ","STUDENT_NOTE_READ","STUDENT_NOTE_MANAGE","STUDENT_HEALTH_READ","STUDENT_HEALTH_UPDATE"].into_iter().map(|p|json!({"permission":p,"source":"manual","academicYearId":"y1","scopes":[{"kind":"class_group","classGroupId":"a"}]})).collect::<Vec<_>>();
    db.execute(
        "UPDATE profiles SET doc=json_set(doc,'$.grants',json(?)) WHERE kind='staff'",
        [json!(grants).to_string()],
    )
    .unwrap();
    let list = post(&mut db, "entities/student-notes/list", json!({"$limit":1})).unwrap();
    assert_eq!(list[0]["id"], "3");
    assert_eq!(
        post(&mut db, "entities/student-notes/count", json!({})).unwrap(),
        json!({"count":1})
    );
    for id in ["1", "2"] {
        assert_eq!(
            post(
                &mut db,
                "commands/update-student-note",
                json!({"noteId":id,"body":"Edited"})
            ),
            Err(Error::Forbidden)
        );
    }
    assert_eq!(
        post(
            &mut db,
            "commands/upsert-student-health-profile",
            json!({"studentId":"s2"})
        ),
        Err(Error::Forbidden)
    );
    let visible = post(&mut db, "entities/student-health-profiles/list", json!({})).unwrap();
    assert_eq!(visible.as_array().unwrap().len(), 1);
    assert_eq!(visible[0]["studentId"], "s1");
}

#[edaya_foundation::scenario]
fn calendar_batch_and_dashboard_event_rollback_together() {
    let mut db = school();
    db.execute(
        "UPDATE school SET doc=json_set(doc,'$.ownerSubjectId','owner')",
        [],
    )
    .unwrap();
    let event = json!({"schoolId":"eden","academicYearId":"y1","id":"event","kind":"holiday","title":"Closed","isNonSchoolDay":true,"startDate":"2026-09-04","endDate":"2026-09-04"});
    let mut invalid = event.clone();
    invalid["id"] = json!("other");
    invalid["scopeKind"] = json!("class_group");
    invalid["scopeId"] = json!("b");
    assert_eq!(
        post(
            &mut db,
            "entities/calendar-events/batch-save",
            json!({"entities":[event,invalid]})
        ),
        Err(Error::Forbidden)
    );
    assert_eq!(
        post(&mut db, "entities/calendar-events/count", json!({})).unwrap(),
        json!({"count":0})
    );
    let dashboard = |db: &mut Database| {
        post(
            db,
            "queries/get-school-overview",
            json!({"schoolId":"eden","academicYearId":"y1","referenceDate":"2026-09-01"}),
        )
        .unwrap()
    };
    assert_eq!(dashboard(&mut db)["upcoming"], json!([]));
    post(&mut db, "commands/create-calendar-event", event).unwrap();
    let shown = dashboard(&mut db);
    assert_eq!(shown["upcoming"][0]["kind"], "holiday");
    assert_eq!(shown["upcoming"][0]["title"], "Closed");
    assert_eq!(
        post(
            &mut db,
            "entities/calendar-events/batch-delete",
            json!({"ids":["event","unavailable"]})
        ),
        Err(Error::Missing)
    );
    assert_eq!(
        post(&mut db, "entities/calendar-events/count", json!({})).unwrap(),
        json!({"count":1})
    );
}
