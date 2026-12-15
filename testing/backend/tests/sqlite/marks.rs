use super::*;

fn run_grading(db: &mut Connection) {
    for _ in 0..15 {
        if !grade_page(db).unwrap() {
            return;
        }
    }
    panic!("pending grading work")
}

fn report_db() -> Connection {
    let mut db = marks_db();
    for permission in [
        "REPORT_CARD_CONFIGURE",
        "GRADE_SCALE_CONFIGURE",
        "REPORT_CARD_GENERATE",
        "REPORT_CARD_PUBLISH",
        "REPORT_CARD_COMMENT",
    ] {
        let grant = json!({"permission":permission,"source":"manual","scopes":[{"kind":"school"}]});
        db.execute(
            "UPDATE profiles SET doc=json_insert(doc,'$.grants[#]',json(?)) WHERE actor='staff-id'",
            [grant.to_string()],
        )
        .unwrap();
    }
    teacher_request(
        &mut db,
        "POST",
        "commands/record-assessment-results",
        write_scores(),
    )
    .unwrap();
    teacher_request(
        &mut db,
        "POST",
        "commands/submit-assessment-marks",
        json!({"assessmentId":"quiz","expectedRevision":1,"requestId":"submit"}),
    )
    .unwrap();
    let scale = "commands/configure-grade-scale";
    post(&mut db,scale,json!({"requestId":"scale","id":"letters","expectedRevision":0,"action":"metadata","metadata":{"name":"Percentage","minScore":0,"maxScore":100}})).unwrap();
    post(&mut db,scale,json!({"requestId":"threshold","id":"letters","expectedRevision":0,"action":"interval","interval":{"id":"a","letter":"A","minScore":0,"interpretation":"Passed"}})).unwrap();
    post(&mut db,"commands/configure-grading",json!({"requestId":"apply","gradeLevelId":"g0","academicYearId":"y1","scaleId":"letters","expectedRevision":0,"confirmed":true})).unwrap();
    db
}

#[test]
fn marks_batch_and_submission_roll_back_with_receipts_and_projections() {
    let mut db = marks_db();
    let write = "commands/record-assessment-results";
    let submit = "commands/submit-assessment-marks";
    let input = json!({"requestId":"submit","assessmentId":"quiz","expectedRevision":1});
    let progress = |db: &Connection| {
        db.query_row(
            "SELECT completed FROM dashboard_grading WHERE assessment='quiz' AND student='s1'",
            [],
            |row| row.get::<_, u32>(0),
        )
        .unwrap()
    };
    db.execute_batch("CREATE TRIGGER fail_commit BEFORE INSERT ON command_receipts BEGIN SELECT RAISE(ABORT,'save failed'); END;").unwrap();
    assert_eq!(
        teacher_request(&mut db, "POST", write, write_scores()),
        Err(Error::Storage)
    );
    assert_eq!(progress(&db), 0);
    db.execute_batch("DROP TRIGGER fail_commit").unwrap();
    let saved = teacher_request(&mut db, "POST", write, write_scores()).unwrap();
    assert_eq!(progress(&db), 1);
    db.execute_batch("CREATE TRIGGER fail_notification BEFORE INSERT ON command_outbox BEGIN SELECT RAISE(ABORT,'notify failed'); END;").unwrap();
    assert_eq!(
        teacher_request(&mut db, "POST", submit, input.clone()),
        Err(Error::Storage)
    );
    assert_eq!(
        teacher_request(&mut db, "POST", write, write_scores()).unwrap(),
        saved
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM family_marks", [], |r| r
            .get::<_, u32>(0))
            .unwrap(),
        0
    );
    db.execute_batch("DROP TRIGGER fail_notification").unwrap();
    let result = teacher_request(&mut db, "POST", submit, input.clone()).unwrap();
    assert_eq!(
        teacher_request(&mut db, "POST", submit, input).unwrap(),
        result
    );
    assert_eq!(
        teacher_request(&mut db, "POST", write, write_scores()).unwrap()[0]["revision"],
        1
    );
    db.execute("DELETE FROM teacher_assignments WHERE id='lit-a'", [])
        .unwrap();
    assert_eq!(
        teacher_request(&mut db, "POST", write, write_scores()),
        Err(Error::Forbidden)
    );
}

#[test]
fn grading_configuration_and_published_reports_guard_marks() {
    let mut db = marks_db();
    let policy = json!({"academicYearId":"y1","revision":1,"status":"completed","scale":{"id":"scale","schoolId":"eden","name":"Letters","minScore":0,"maxScore":100,"decimalPlaces":1,"roundingMode":"truncate","revision":1,"intervalConvention":"continuous","ranges":[{"id":"low","letter":"C","minScore":0,"maxScore":70},{"id":"high","letter":"A","minScore":70,"maxScore":100}]}});
    db.execute("UPDATE grade_levels SET doc=json_set(doc,'$.gradingPolicies',json_array(json(?))) WHERE id='g0'",[policy.to_string()]).unwrap();
    let mut batch = write_scores();
    batch["expectedGradingRevision"] = json!(0);
    let path = "commands/record-assessment-results";
    assert!(matches!(
        teacher_request(&mut db, "POST", path, batch.clone()),
        Err(Error::Conflict("GRADING_REVISION_CONFLICT", _))
    ));
    batch["expectedGradingRevision"] = json!(1);
    let saved = teacher_request(&mut db, "POST", path, batch).unwrap();
    assert_eq!(saved[0]["calculation"]["mention"]["code"], "A");
    assert_eq!(saved[0]["calculation"]["reportedValue"], 70.0);
    teacher_request(
        &mut db,
        "POST",
        "commands/submit-assessment-marks",
        json!({"requestId":"submit","assessmentId":"quiz","expectedRevision":1}),
    )
    .unwrap();
    let cmd = json!({"requestId":"change","expectedRevision":2,"assessmentId":"quiz","reason":"Review","changes":[{"resultId":"first","proposed":{"score":16,"designation":"scored","notes":null}}]});
    let change = teacher_request(
        &mut db,
        "POST",
        "commands/request-assessment-marks-correction",
        cmd,
    )
    .unwrap();
    let approve = "commands/approve-assessment-marks-correction";
    let input = json!({"requestId":"approve","correctionId":change["id"],"expectedVersion":0});
    db.execute(
        "INSERT INTO dashboard_reports VALUES('report','p1','s1',1)",
        [],
    )
    .unwrap();
    assert!(matches!(
        post(&mut db, approve, input.clone()),
        Err(Error::Conflict("PUBLISHED_REPORT_CARD_IMMUTABLE", _))
    ));
    db.execute("DELETE FROM dashboard_reports", []).unwrap();
    db.execute(
        "UPDATE grade_levels SET doc=json_set(doc,'$.gradingPolicies[0].revision',2) WHERE id='g0'",
        [],
    )
    .unwrap();
    assert!(matches!(
        post(&mut db, approve, input),
        Err(Error::Conflict("GRADING_REVISION_CONFLICT", _))
    ));
    assert_eq!(
        teacher_request(&mut db, "POST", path, write_scores()).unwrap_err(),
        Error::Conflict(
            "COMMAND_REPLAY_CONFLICT",
            "Request identity was already used with different input".into()
        )
    );
}

#[test]
fn unified_review_includes_grade_requests_and_checks_staff_scope() {
    let mut db = marks_db();
    teacher_request(
        &mut db,
        "POST",
        "commands/record-assessment-results",
        write_scores(),
    )
    .unwrap();
    teacher_request(
        &mut db,
        "POST",
        "commands/submit-assessment-marks",
        json!({"requestId":"submit","assessmentId":"quiz","expectedRevision":1}),
    )
    .unwrap();
    let change = teacher_request(&mut db, "POST", "commands/request-assessment-marks-correction",
        json!({"requestId":"change","expectedRevision":2,"assessmentId":"quiz","reason":"Review",
            "changes":[{"resultId":"first","proposed":{"score":16,"designation":"scored","notes":null}}]})).unwrap();
    let list = "queries/list-teacher-corrections";
    let detail = "queries/get-teacher-correction";
    let id = json!({"correctionId":change["id"]});
    let all = post(&mut db, list, json!({})).unwrap();
    assert_eq!(all["total"], 1);
    let page = post(
        &mut db,
        list,
        json!({"workflow":"grades","search":"quiz","studentId":"s1","periodId":"p1"}),
    )
    .unwrap();
    assert_eq!(all, page);
    assert_eq!(page["items"][0]["title"], "Quiz");
    assert_eq!(page["items"][0]["workflow"], "grades");
    assert_eq!(page["items"][0]["students"][0]["id"], "s1");
    assert_eq!(
        post(&mut db, list, json!({"workflow":"logbook"})).unwrap()["total"],
        0
    );
    assert_eq!(
        post(&mut db, list, json!({"offset":1})).unwrap()["items"],
        json!([])
    );
    let item = post(&mut db, detail, id.clone()).unwrap();
    assert_eq!(item["allowedActions"]["approve"], true);
    assert_eq!(item["allowedActions"]["withdraw"], false);
    assert_eq!(item["correction"]["changes"][0]["proposed"]["score"], 16.0);
    assert_eq!(
        teacher_request(&mut db, "POST", detail, id.clone()),
        Err(Error::Forbidden)
    );
    db.execute(
        "UPDATE profiles SET doc=json_set(doc,'$.grants',json('[]')) WHERE actor='staff-id'",
        [],
    )
    .unwrap();
    assert_eq!(post(&mut db, detail, id), Err(Error::Forbidden));
    assert_eq!(
        post(&mut db, list, json!({"workflow":"grades"})).unwrap()["total"],
        0
    );
}

#[test]
fn moving_a_lesson_checks_saved_marks_and_invalidates_the_sheet_revision() {
    let mut db = marks_db();
    teacher_request(
        &mut db,
        "POST",
        "commands/record-assessment-results",
        write_scores(),
    )
    .unwrap();
    let grant =
        json!({"permission":"TIMETABLE_MANAGE","source":"manual","scopes":[{"kind":"school"}]});
    db.execute(
        "UPDATE profiles SET doc=json_insert(doc,'$.grants[#]',json(?)) WHERE actor='staff-id'",
        [grant.to_string()],
    )
    .unwrap();
    let move_lesson = |db: &mut Connection, day: &str| {
        post(
            db,
            "commands/reschedule-occurrence",
            json!({"lessonSessionId":"lesson-1","startsAt":format!("{day}T09:00:00Z"),"endsAt":format!("{day}T10:00:00Z")}),
        )
    };
    let check = |db: &mut Connection| {
        teacher_request(
            db,
            "POST",
            "queries/get-assessment-marks-review",
            json!({"assessmentId":"quiz"}),
        )
        .unwrap()["assessment"]["marksRevision"]
            .clone()
    };
    assert!(matches!(
        move_lesson(&mut db, "2026-08-31"),
        Err(Error::Conflict("SUBJECT_ENROLLMENT_HISTORY_CONFLICT", _))
    ));
    assert_eq!(check(&mut db), 1);
    move_lesson(&mut db, "2026-11-12").unwrap();
    assert_eq!(check(&mut db), 2);
}

#[test]
fn mark_recalculation_and_publication_are_atomic_and_retryable() {
    let mut db = report_db();
    let generate = "commands/generate-report-card-result";
    let input = json!({"studentId":"s1","periodId":"p1","id":"report"});
    assert!(matches!(
        post(&mut db, generate, input.clone()),
        Err(Error::Conflict("GRADING_UPDATE_IN_PROGRESS", _))
    ));
    db.execute_batch("CREATE TRIGGER fail_cursor BEFORE UPDATE ON grade_levels BEGIN SELECT RAISE(ABORT,'cursor'); END;").unwrap();
    assert_eq!(grade_page(&mut db), Err(Error::Storage));
    assert_eq!(
        db.query_row(
            "SELECT doc->>'$.calculation' FROM assessment_results WHERE id='first'",
            [],
            |r| r.get::<_, Option<String>>(0)
        )
        .unwrap(),
        None
    );
    db.execute_batch("DROP TRIGGER fail_cursor").unwrap();
    run_grading(&mut db);
    let draft = post(&mut db, generate, input.clone()).unwrap();
    assert_eq!(draft["overallAverage"], 70.0);
    assert_eq!(draft["version"], 2);
    let query = "commands/publish-report-card-result";
    let publish = json!({"id":"report","periodId":"p1","studentId":"s1","reviewedDraftVersion":2,"reviewedGradingRevision":1,"reviewedReportConfigurationRevision":0});
    db.execute_batch("CREATE TRIGGER fail_issue BEFORE INSERT ON command_outbox WHEN NEW.event='bulletin.requested' BEGIN SELECT RAISE(ABORT,'issue'); END;").unwrap();
    assert_eq!(post(&mut db, query, publish.clone()), Err(Error::Storage));
    assert_eq!(
        db.query_row(
            "SELECT published FROM dashboard_reports WHERE id='report'",
            [],
            |r| r.get::<_, u32>(0)
        )
        .unwrap(),
        0
    );
    db.execute_batch("DROP TRIGGER fail_issue").unwrap();
    let issued = post(&mut db, query, publish.clone()).unwrap();
    assert_eq!(issued, post(&mut db, query, publish.clone()).unwrap());
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM command_outbox WHERE resource='report'",
            [],
            |r| r.get::<_, u32>(0)
        )
        .unwrap(),
        2
    );
    db.execute(
        "UPDATE profiles SET doc=json_set(doc,'$.grants',json('[]')) WHERE kind='staff'",
        [],
    )
    .unwrap();
    assert_eq!(post(&mut db, query, publish), Err(Error::Forbidden));
}

#[test]
fn a_superseded_grading_job_cannot_overwrite_a_newer_scale() {
    let mut db = report_db();
    assert!(grade_page(&mut db).unwrap());
    post(&mut db,"commands/configure-grade-scale",json!({"requestId":"scale2","id":"letters","expectedRevision":1,"action":"metadata","metadata":{"name":"Out of ten","minScore":0,"maxScore":10}})).unwrap();
    post(&mut db,"commands/configure-grading",json!({"requestId":"apply2","gradeLevelId":"g0","academicYearId":"y1","scaleId":"letters","expectedRevision":1,"confirmed":true})).unwrap();
    run_grading(&mut db);
    let draft = post(
        &mut db,
        "commands/generate-report-card-result",
        json!({"studentId":"s1","periodId":"p1","id":"report"}),
    )
    .unwrap();
    assert_eq!(draft["overallAverage"], 7.0);
    assert_eq!(draft["gradingPolicyRevision"], 2);
    let before = post(
        &mut db,
        "queries/get-report-configuration",
        json!({"gradeLevelId":"g0","academicYearId":"y1"}),
    )
    .unwrap();
    assert_eq!(before["settings"]["revision"], 0);
    post(&mut db,"commands/configure-report-settings",json!({"gradeLevelId":"g0","academicYearId":"y1","expectedRevision":0,"passThreshold":5,"requestId":"setting"})).unwrap();
    let row = request(&mut db, "GET", "entities/results/report", json!({})).unwrap();
    assert_eq!(row["calculationStale"], true);
    assert_eq!(row["version"], 3);
    assert!(row.get("rank").is_none());
}
