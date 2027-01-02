use super::*;

fn run_grading(db: &mut Database) {
    for _ in 0..15 {
        if !grade_page(db).unwrap() {
            return;
        }
    }
    panic!("pending grading work")
}

fn report_db() -> Database {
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

#[edaya_foundation::scenario]
fn marks_batch_and_submission_roll_back_with_receipts_and_projections() {
    let mut db = marks_db();
    let write = "commands/record-assessment-results";
    let submit = "commands/submit-assessment-marks";
    let input = json!({"requestId":"submit","assessmentId":"quiz","expectedRevision":1});
    let progress = |db: &Database| {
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

#[edaya_foundation::scenario]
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

#[edaya_foundation::scenario]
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

#[edaya_foundation::scenario]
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
    let move_lesson = |db: &mut Database, day: &str| {
        post(
            db,
            "commands/reschedule-occurrence",
            json!({"lessonSessionId":"lesson-1","startsAt":format!("{day}T09:00:00Z"),"endsAt":format!("{day}T10:00:00Z")}),
        )
    };
    let check = |db: &mut Database| {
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

#[edaya_foundation::scenario]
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

#[edaya_foundation::scenario]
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

#[edaya_foundation::scenario]
fn a_failed_grading_job_can_only_be_restarted_by_a_ticket_for_this_school() -> Result<()> {
    use edaya_application::jobs::OwnerJob;
    use edaya_platform::domain::projections::Ticket;
    use edaya_school::services::read_models::projections;
    let db = report_db();
    let closed = "2028-01-01T00:00:00Z".parse().unwrap();
    assert_eq!(run_job(&db, OwnerJob::Academic, closed)?, Some(1000));
    let now = "2026-12-12T09:30:00Z".parse().unwrap();
    let id = db
        .query_row("SELECT id FROM school_failures", [], |row| {
            row.get::<_, String>(0)
        })
        .unwrap();
    let repo = Store::open(FixtureSql(&db), &SchoolId::new("eden")?)?;
    let policy = school_policy().unwrap();
    let retry = |school: &str| {
        projections::retry(
            &repo,
            &policy,
            &Ticket {
                school: SchoolId::new(school)?,
                id: id.clone(),
            },
            now,
        )
    };
    assert_eq!(retry("another"), Err(Error::Forbidden));
    assert_eq!(count_rows(&db, "school_failures"), 1);
    assert!(retry("eden")?);
    assert_eq!(count_rows(&db, "school_failures"), 0);
    assert!(retry("eden")?);
    for _ in 0..10 {
        if run_job(&db, OwnerJob::Academic, now)?.is_none() {
            break;
        }
    }
    assert_eq!(run_job(&db, OwnerJob::Academic, now)?, None);
    assert_eq!(
        count_rows(
            &db,
            "assessment_results WHERE doc->>'$.calculation' IS NOT NULL"
        ),
        1
    );
    Ok(())
}
#[edaya_foundation::scenario]
fn revised_scale_rebuilds_an_existing_draft_before_publication_and_rejects_stale_review() {
    let mut db = report_db();
    run_grading(&mut db);
    let generate = "commands/generate-report-card-result";
    let input = json!({"studentId":"s1","periodId":"p1","id":"earlier"});
    let before = post(&mut db, generate, input).unwrap();
    assert_eq!(before["overallAverage"], 70.0);
    post(&mut db,"commands/configure-grade-scale",json!({"requestId":"scale2","id":"letters","expectedRevision":1,"action":"metadata","metadata":{"name":"Out of ten","minScore":0,"maxScore":10}})).unwrap();
    post(&mut db,"commands/configure-grading",json!({"requestId":"apply2","gradeLevelId":"g0","academicYearId":"y1","scaleId":"letters","expectedRevision":1,"confirmed":true})).unwrap();
    run_grading(&mut db);
    let rebuilt = request(&mut db, "GET", "entities/results/earlier", json!({})).unwrap();
    assert_eq!(rebuilt["gradingPolicyRevision"], 2, "{rebuilt}");
    assert_eq!(rebuilt["overallAverage"], 7.0);
    assert!(rebuilt["version"].as_u64() > before["version"].as_u64());
    let stale = json!({"id":"earlier","periodId":"p1","studentId":"s1","reviewedDraftVersion":before["version"],"reviewedGradingRevision":1,"reviewedReportConfigurationRevision":0});
    assert!(matches!(
        post(&mut db, "commands/publish-report-card-result", stale),
        Err(Error::Conflict(_, _))
    ));
    assert_eq!(count_rows(&db, "dashboard_reports WHERE published=1"), 0);
}

#[edaya_foundation::scenario]
fn report_modules_reject_partial_reorders_and_remove_assignments_on_deletion() {
    let mut db = report_db();
    run_grading(&mut db);
    let path = "commands/configure-report-modules";
    let edit = |id: &str, revision: u32, mut payload: Value| {
        payload["gradeLevelId"] = json!("g0");
        payload["academicYearId"] = json!("y1");
        payload["expectedRevision"] = json!(revision);
        payload["requestId"] = json!(id);
        payload
    };
    let save = edit(
        "create",
        0,
        json!({"action":"save","module":{"id":"languages","name":"Languages","order":1}}),
    );
    let created = post(&mut db, path, save.clone()).unwrap();
    assert_eq!(created["modules"][0]["order"], 1);
    assert_eq!(post(&mut db, path, save).unwrap(), created);
    let order = json!({"moduleId":"languages","order":2});
    let invalid = edit(
        "invalid",
        1,
        json!({"action":"reorder","moduleOrders":[order,order]}),
    );
    assert!(matches!(
        post(&mut db, path, invalid),
        Err(Error::Conflict("REPORT_MODULE_DUPLICATED", _))
    ));
    let read = |db: &mut Database| {
        post(
            db,
            "queries/get-report-configuration",
            json!({"gradeLevelId":"g0","academicYearId":"y1"}),
        )
        .unwrap()
    };
    assert_eq!(read(&mut db), created);
    let changed = post(
        &mut db,
        path,
        edit(
            "move",
            1,
            json!({"action":"reorder","moduleOrders":[order]}),
        ),
    )
    .unwrap();
    assert_eq!(changed["modules"][0]["order"], 2);
    let subject = json!({"subjectId":"literature","moduleId":"languages","order":1});
    let duplicate = edit(
        "duplicate",
        2,
        json!({"action":"assign","assignments":[subject,subject]}),
    );
    assert!(matches!(
        post(&mut db, path, duplicate),
        Err(Error::Conflict("REPORT_SUBJECT_DUPLICATED", _))
    ));
    assert_eq!(read(&mut db), changed);
    let assigned = post(
        &mut db,
        path,
        edit(
            "assign",
            2,
            json!({"action":"assign","assignments":[subject]}),
        ),
    )
    .unwrap();
    assert_eq!(assigned["subjects"][0]["reportModuleId"], "languages");
    let remove = json!({"action":"delete","moduleId":"languages"});
    assert!(matches!(
        post(&mut db, path, edit("stale", 2, remove.clone())),
        Err(Error::Conflict("REPORT_CONFIGURATION_REVISION_CONFLICT", _))
    ));
    let removed = post(&mut db, path, edit("remove", 3, remove)).unwrap();
    assert_eq!(removed["modules"], json!([]));
    assert!(removed["subjects"][0]["reportModuleId"].is_null());
    assert_eq!(removed["settings"]["revision"], 4);
}

#[edaya_foundation::scenario]
fn in_use_scales_keep_the_base_interval_and_do_not_accept_unrepresentable_thresholds() {
    let mut db = report_db();
    run_grading(&mut db);
    let path = "commands/configure-grade-scale";
    let command = |req: &str, action: &str, revision: u32| json!({"requestId":req,"action":action,"id":"letters","expectedRevision":revision});
    let rejected = |db: &mut Database, input: Value, code: &str| {
        let result = post(db, path, input);
        assert!(
            matches!(&result,Err(Error::Conflict(c,_)) if *c==code),
            "{code}: {result:?}"
        );
    };
    rejected(
        &mut db,
        command("stale", "delete", 0),
        "GRADE_SCALE_REVISION_CONFLICT",
    );
    rejected(
        &mut db,
        command("delete", "delete", 1),
        "GRADE_SCALE_IN_USE",
    );
    let mut drop_base = command("remove", "remove-interval", 1);
    drop_base["intervalId"] = json!("a");
    rejected(&mut db, drop_base.clone(), "GRADE_SCALE_INCOMPLETE");
    let mut add = command("add", "interval", 1);
    add["interval"] = json!({"id":"high","letter":"A+","minScore":80,"interpretation":"Excellent"});
    let revised = post(&mut db, path, add).unwrap();
    assert_eq!(revised["revision"], 2, "{revised}");
    drop_base["expectedRevision"] = json!(2);
    rejected(&mut db, drop_base, "BASE_INTERVAL_REQUIRED");
    let mut upper = command("undo", "remove-interval", 2);
    upper["intervalId"] = json!("high");
    let restored = post(&mut db, path, upper).unwrap();
    assert_eq!(restored["ranges"].as_array().unwrap().len(), 1);
    for threshold in [100.1, 50.01, -0.1] {
        let invalid = json!({"gradeLevelId":"g0","academicYearId":"y1","expectedRevision":0,"passThreshold":threshold,"requestId":"threshold-change"});
        assert!(matches!(
            post(&mut db, "commands/configure-report-settings", invalid),
            Err(Error::Conflict("INVALID_REPORT_PASS_THRESHOLD", _))
        ));
    }
    let valid = json!({"gradeLevelId":"g0","academicYearId":"y1","expectedRevision":0,"passThreshold":50.1,"requestId":"threshold-change"});
    assert_eq!(
        post(&mut db, "commands/configure-report-settings", valid).unwrap()["settings"]["passThreshold"],
        50.1
    );
}

#[edaya_foundation::scenario]
fn family_occurrence_exposes_only_the_linked_students_submitted_grade() {
    let mut db = marks_db();
    let lookup = |db: &Database, id: &str, student: &str, kind: &str| {
        family_read(
            db,
            "guardian/calendar/occurrence",
            json!({"studentId":student,"academicYearId":"y1","occurrenceId":id,"kind":kind}),
            "y1",
        )
    };
    teacher_request(
        &mut db,
        "POST",
        "commands/record-assessment-results",
        write_scores(),
    )
    .unwrap();
    assert!(
        lookup(&db, "quiz", "s1", "assessment").unwrap()["occurrence"]["assessment"]["mark"]
            .is_null()
    );
    assert!(lookup(&db, "quiz", "s2", "assessment").unwrap()["occurrence"].is_null());
    assert_eq!(
        lookup(&db, "quiz", "unlinked", "assessment"),
        Err(Error::Forbidden)
    );
    assert!(matches!(
        lookup(&db, "quiz", "s1", "report"),
        Err(Error::Invalid(_))
    ));
    teacher_request(
        &mut db,
        "POST",
        "commands/submit-assessment-marks",
        json!({"assessmentId":"quiz","expectedRevision":1,"requestId":"submit"}),
    )
    .unwrap();
    let exam = lookup(&db, "quiz", "s1", "assessment").unwrap();
    assert_eq!(
        exam["occurrence"]["assessment"]["mark"]["score"], 14.0,
        "{exam}"
    );
    let lesson = lookup(&db, "lesson-1", "s1", "lesson").unwrap();
    assert_eq!(lesson["occurrence"]["kind"], "lesson");
    assert!(lesson["occurrence"]["assessment"].is_null());
    assert!(lookup(&db, "missing", "s1", "lesson").unwrap()["occurrence"].is_null());
}

mod invalidation;
mod split_publication;

#[edaya_foundation::scenario]
fn family_keeps_the_publication_while_staff_recalculate_a_revision() -> Result<()> {
    let mut db = report_db();
    run_grading(&mut db);
    let generate = "commands/generate-report-card-result";
    let input = json!({"studentId":"s1","periodId":"p1","id":"report"});
    let draft = post(&mut db, generate, input.clone())?;
    let publish = json!({"id":"report","periodId":"p1","studentId":"s1","reviewedDraftVersion":draft["version"],"reviewedGradingRevision":1,"reviewedReportConfigurationRevision":0});
    post(
        &mut db,
        "commands/publish-report-card-result",
        publish.clone(),
    )?;
    let overview = |db: &Database| {
        family_read(
            db,
            "guardian/results/overview",
            json!({"studentId":"s1","periodId":"p1"}),
            "y1",
        )
    };
    let first = overview(&db)?;
    assert_eq!(first["state"], "published");
    assert_eq!(first["average"], 70.0);
    post(
        &mut db,
        "commands/configure-grade-scale",
        json!({"requestId":"scale2","id":"letters","expectedRevision":1,"action":"metadata","metadata":{"name":"Out of ten","minScore":0,"maxScore":10}}),
    )?;
    post(
        &mut db,
        "commands/configure-grading",
        json!({"requestId":"apply2","gradeLevelId":"g0","academicYearId":"y1","scaleId":"letters","expectedRevision":1,"confirmed":true}),
    )?;
    run_grading(&mut db);
    let next = post(&mut db, generate, input)?;
    assert_eq!(next["revisedDraft"]["overallAverage"], 7.0);
    assert_eq!(overview(&db)?, first);
    let mut approve = publish;
    approve["reviewedDraftVersion"] = next["revisedDraft"]["version"].clone();
    approve["reviewedGradingRevision"] = json!(2);
    let revised = post(&mut db, "commands/publish-report-card-result", approve)?;
    assert_eq!(revised["publicationHistory"][0]["overallAverage"], 70.0);
    assert_eq!(overview(&db)?["average"], 7.0);
    Ok(())
}

#[edaya_foundation::scenario]
fn family_aggregate_ranks_published_sources_until_one_needs_review() -> Result<()> {
    let mut db = report_db();
    run_grading(&mut db);
    let generate = "commands/generate-report-card-result";
    let first = json!({"studentId":"s1","periodId":"p1","id":"report"});
    let draft = post(&mut db, generate, first.clone())?;
    post(
        &mut db,
        "commands/publish-report-card-result",
        json!({
            "id":"report","periodId":"p1","studentId":"s1","reviewedDraftVersion":draft["version"],
            "reviewedGradingRevision":1,"reviewedReportConfigurationRevision":0
        }),
    )?;
    db.execute_batch("
        INSERT INTO academic_periods(doc) SELECT json_set(doc,'$.id','p2') FROM academic_periods WHERE id='p1';
        INSERT INTO academic_periods(doc) SELECT json_set(doc,'$.id','annual') FROM academic_periods WHERE id='p1';
        INSERT INTO report_cards(doc) SELECT json_set(doc,'$.id','second','$.periodId','p2',
            '$.sectionResults[0].grading.value',40,'$.sectionResults[0].average',40)
            FROM report_cards WHERE id='report';
    ").unwrap();
    let aggregate = json!({"id":"annual-draft","studentId":"s1","periodId":"annual",
        "aggregation":{"source":"report_cards","sourcePeriodIds":["p2","p1"],
            "periodWeightsByPeriodId":{"p2":2,"p1":1}}});
    let draft = post(&mut db, generate, aggregate)?;
    assert_eq!(draft["overallAverage"], 50.0);
    let versions = &draft["aggregation"]["sourceReportVersions"];
    assert_eq!(versions[0]["resultId"], "second");
    assert_eq!(versions[1]["resultId"], "report");
    let overview = |db: &Database| {
        family_read(
            db,
            "guardian/results/overview",
            json!({"studentId":"s1","periodId":"annual"}),
            "y1",
        )
    };
    let annual = overview(&db)?;
    assert_eq!(annual["average"], 50.0);
    assert_eq!(annual["sections"][0]["rank"], 1);
    post(&mut db, generate, first)?;
    let pending = overview(&db)?;
    assert_eq!(pending["calculationReady"], false);
    assert!(pending["average"].is_null());
    assert!(pending["sections"][0].get("rank").is_none());
    Ok(())
}
