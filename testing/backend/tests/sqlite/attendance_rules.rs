use super::*;

#[edaya_foundation::scenario]
fn retry_after_lost_response_is_atomic_and_rechecks_access() {
    let mut db = school();
    enroll(&mut db);
    let first = post(&mut db, SUBMIT, submission()).unwrap();
    let replay = post(&mut db, SUBMIT, submission()).unwrap();
    assert_eq!(first, replay);
    assert_counts(&db, 1);
    let mut different = submission();
    different["entries"][0]["status"] = json!("late");
    assert!(matches!(
        post(&mut db, SUBMIT, different),
        Err(Error::Conflict("COMMAND_REPLAY_CONFLICT", _))
    ));
    db.execute(
        "UPDATE profiles SET doc=json_set(doc,'$.grants',json('[]')) WHERE kind='staff'",
        [],
    )
    .unwrap();
    assert_eq!(post(&mut db, SUBMIT, submission()), Err(Error::Forbidden));
    assert_counts(&db, 1);
}

#[edaya_foundation::scenario]
fn late_failure_rolls_back_a_whole_call_including_the_receipt() {
    let mut db = school();
    enroll(&mut db);
    db.execute_batch("CREATE TEMP TRIGGER fail BEFORE INSERT ON command_outbox BEGIN SELECT RAISE(ABORT,'unavailable'); END;").unwrap();
    assert_eq!(post(&mut db, SUBMIT, submission()), Err(Error::Storage));
    assert_counts(&db, 0);
    db.execute_batch("DROP TRIGGER fail;").unwrap();
    post(&mut db, SUBMIT, submission()).unwrap();
    assert_counts(&db, 1);
}

#[edaya_foundation::scenario]
fn late_failure_cannot_orphan_a_student() {
    let mut db = school();
    enroll(&mut db);
    db.execute_batch("CREATE TEMP TRIGGER fail BEFORE INSERT ON enrollments BEGIN SELECT RAISE(ABORT,'full'); END;").unwrap();
    let promotion = json!({"enrollmentId":"e1","nextEnrollmentId":"e2","nextClassGroupId":"b","effectiveAt":"2027-09-01T00:00:00Z"});
    assert_eq!(
        post(&mut db, "commands/promote-student", promotion.clone()),
        Err(Error::Storage)
    );
    let roster = post(
        &mut db,
        "queries/get-attendance-roster",
        json!({"classGroupId":"a"}),
    )
    .unwrap();
    assert_eq!(roster["students"][0]["id"], "s1");
    db.execute_batch("DROP TRIGGER fail;").unwrap();
    let successor = post(&mut db, "commands/promote-student", promotion).unwrap();
    assert_eq!(successor["previousEnrollmentId"], "e1");
    assert_eq!(successor["enrollmentIndex"], 2);
    let picker = family_read(&db, "guardian/child-choices", json!({}), "y1").unwrap();
    assert_eq!(
        picker["children"][0],
        json!({"id":"s1","schoolId":"eden","firstName":"Ben",
        "lastName":"Test","status":"active","identifier":null,"photoUrl":null})
    );
    assert_eq!(picker["enrollments"][0]["academicYearId"], "y1");
    assert_eq!(picker["enrollments"][1]["academicYearId"], "y2");
    assert_eq!(
        family_read(&db, "entities/enrollments/list", json!({}), "y1")
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        1
    );
    // Attendance on an earlier date still belongs to the prior placement.
    post(&mut db, SUBMIT, submission()).unwrap();
    let mut after = submission();
    after["requestId"] = json!("after");
    after["occurrence"]["date"] = json!("2027-09-01");
    assert_eq!(post(&mut db, SUBMIT, after), Err(Error::Forbidden));
}

#[edaya_foundation::scenario]
fn lesson_requires_effective_subject_participation() {
    let mut db = school();
    enroll(&mut db);
    db.execute(
        "UPDATE classes SET doc=json_set(doc,'$.attendanceMode','session') WHERE id='a'",
        [],
    )
    .unwrap();
    let lesson = json!({"id":"lesson","classGroupId":"a","classSubjectId":"math","timetableTeacherIds":["teacher-id"],"startsAt":"2026-09-03T08:00:00Z"});
    db.execute("INSERT INTO lessons(doc) VALUES (?)", [lesson.to_string()])
        .unwrap();
    let mut input = submission();
    input["occurrence"] = json!({"kind":"lesson","lessonSessionId":"lesson"});
    assert_eq!(post(&mut db, SUBMIT, input.clone()), Err(Error::Forbidden));
    setup_subjects(&db);
    choose_subject(&db, "math", "e1");
    assert_eq!(post(&mut db, SUBMIT, input).unwrap()["id"], "lesson:lesson");
    assert_counts(&db, 1);
}

#[edaya_foundation::scenario]
fn rescheduling_preserves_saved_attendance_and_rolls_back_late_failure() {
    let mut db = school();
    enroll(&mut db);
    choose_subject(&db, "literature-a", "e1");
    db.execute(
        "UPDATE classes SET doc=json_set(doc,'$.attendanceMode','session') WHERE id='a'",
        [],
    )
    .unwrap();
    let mut input = submission();
    input["occurrence"] = json!({"kind":"lesson","lessonSessionId":"lesson-1"});
    let recorded = post(&mut db, SUBMIT, input).unwrap();
    let move_to = |db: &mut Database, day: &str| {
        post(
            db,
            "commands/reschedule-occurrence",
            json!({
                "lessonSessionId":"lesson-1","startsAt":format!("{day}T09:00:00Z"),"endsAt":format!("{day}T10:00:00Z")
            }),
        )
    };
    assert!(matches!(
        move_to(&mut db, "2026-12-15"),
        Err(Error::Conflict("SUBJECT_ENROLLMENT_HISTORY_CONFLICT", _))
    ));
    db.execute_batch("CREATE TRIGGER block_move BEFORE UPDATE ON lessons BEGIN SELECT RAISE(ABORT,'late failure'); END;").unwrap();
    assert_eq!(move_to(&mut db, "2026-11-14"), Err(Error::Storage));
    let sheet = |db: &Database| -> Value {
        let raw: String = db
            .query_row(
                "SELECT doc FROM attendance_sheets WHERE id='lesson:lesson-1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        serde_json::from_str(&raw).unwrap()
    };
    assert_eq!(sheet(&db), recorded);
    db.execute_batch("DROP TRIGGER block_move;").unwrap();
    move_to(&mut db, "2026-11-14").unwrap();
    let fixed = sheet(&db);
    assert_eq!(fixed["date"], "2026-11-14T09:00:00.000Z");
    assert_eq!(fixed["version"], 2);
    assert_eq!(fixed["status"], "submitted");
    assert_eq!(fixed["rosterStudentIds"], recorded["rosterStudentIds"]);
    assert_counts(&db, 1);
}

#[edaya_foundation::scenario]
fn one_attendance_call_can_have_two_locales_and_only_one_delivery_each() -> Result<()> {
    let mut db = school();
    enroll(&mut db);
    db.execute_batch("INSERT INTO guardians(doc) SELECT json_set(doc,'$.id','extra','$.subjectId','second-account') FROM guardians WHERE id='guardian-id';
        INSERT INTO account_languages VALUES('second-account','en',1);").unwrap();
    post(
        &mut db,
        "commands/link-guardian-to-student",
        json!({"guardianId":"extra","studentId":"s1","id":"second-link"}),
    )?;
    let mut call = submission();
    call["entries"][0]["status"] = json!("late");
    post(&mut db, SUBMIT, call.clone())?;
    post(&mut db, SUBMIT, call)?;
    assert_eq!(
        count_rows(
            &db,
            "message_deliveries WHERE doc->>'$.eventKey'='attendance.recorded'"
        ),
        2
    );
    assert_eq!(
        count_rows(
            &db,
            "message_deliveries WHERE subject='second-account' AND doc->>'$.title' LIKE '%Late' AND doc->>'$.body' LIKE '%Daily attendance%'"
        ),
        1
    );
    assert_eq!(
        count_rows(
            &db,
            "message_deliveries WHERE subject='owner' AND doc->>'$.title' LIKE '%En retard' AND doc->>'$.body' LIKE '%Appel du jour%'"
        ),
        1
    );
    Ok(())
}
