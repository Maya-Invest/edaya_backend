use super::*;

fn denied(db: &mut Database, path: &str, input: Value, code: &str) {
    let result = post(db, path, input);
    assert!(
        matches!(&result,Err(Error::Conflict(c,_)) if *c==code),
        "{path}: expected {code}, got {result:?}"
    );
}

#[edaya_foundation::scenario]
fn publishing_is_exclusive_and_archival_is_final_for_both_commands_and_entity_saves() {
    let mut db = curriculum_school();
    let current = json!({"academicYearId":"y1"});
    let next = json!({"academicYearId":"y2"});
    let publish = "commands/publish-academic-year";
    let archive = "commands/archive-academic-year";
    let save = "entities/academic-years/save";
    denied(
        &mut db,
        publish,
        next.clone(),
        "ACADEMIC_YEAR_ALREADY_PUBLISHED",
    );
    denied(
        &mut db,
        archive,
        next.clone(),
        "ACADEMIC_YEAR_NOT_PUBLISHED",
    );
    denied(&mut db, publish, current.clone(), "ACADEMIC_YEAR_NOT_DRAFT");
    let mut year = request(&mut db, "GET", "entities/academic-years/y2", json!({})).unwrap();
    year["status"] = json!("published");
    denied(
        &mut db,
        save,
        year.clone(),
        "ACADEMIC_YEAR_ALREADY_PUBLISHED",
    );
    year["status"] = json!("archived");
    denied(
        &mut db,
        save,
        year.clone(),
        "ACADEMIC_YEAR_INVALID_STATUS_TRANSITION",
    );
    year["id"] = json!("bypass");
    denied(&mut db, save, year, "ACADEMIC_YEAR_INVALID_STATUS");
    denied(
        &mut db,
        "entities/academic-years/delete",
        json!({"id":"y2"}),
        "ACADEMIC_YEAR_HAS_DEPENDENCIES",
    );
    let mut closed = post(&mut db, archive, current).unwrap();
    assert_eq!(closed["status"], "archived");
    closed["name"] = json!("Changed");
    denied(&mut db, save, closed, "ACADEMIC_YEAR_ARCHIVED");
    assert_eq!(post(&mut db, publish, next).unwrap()["status"], "published");
}

#[edaya_foundation::scenario]
fn calendar_edits_reconcile_selected_periods_and_rollback_when_a_window_cannot_be_saved() {
    let mut db = curriculum_school();
    choose_subject(&db, "literature-a", "e1");
    let participation = |db: &Database| -> Value {
        let doc: String = db
            .query_row(
                "SELECT doc FROM subject_enrollments WHERE placement='e1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        serde_json::from_str(&doc).unwrap()
    };
    let original = participation(&db);
    let mut period = request(&mut db, "GET", "entities/academic-periods/p1", json!({})).unwrap();
    period["endDate"] = json!("2026-12-18T00:00:00Z");
    let save = "entities/academic-periods/save";
    db.execute_batch("CREATE TRIGGER reject_window BEFORE UPDATE ON subject_enrollments BEGIN SELECT RAISE(ABORT,'storage'); END;").unwrap();
    assert_eq!(post(&mut db, save, period.clone()), Err(Error::Storage));
    assert_eq!(participation(&db), original);
    assert!(
        request(&mut db, "GET", "entities/academic-periods/p1", json!({})).unwrap()["endDate"]
            .as_str()
            .unwrap()
            .starts_with("2026-12-31")
    );
    db.execute_batch("DROP TRIGGER reject_window").unwrap();
    post(&mut db, save, period).unwrap();
    let adjusted = participation(&db);
    assert_eq!(
        adjusted["revision"],
        original["revision"].as_u64().unwrap_or_default() + 1
    );
    assert!(
        adjusted["periods"][0]["endsAt"]
            .as_str()
            .unwrap()
            .starts_with("2026-12-19")
    );
    let mut year = request(&mut db, "GET", "entities/academic-years/y1", json!({})).unwrap();
    year["endDate"] = json!("2026-12-01T00:00:00Z");
    denied(
        &mut db,
        "entities/academic-years/save",
        year.clone(),
        "ACADEMIC_YEAR_EXCLUDES_PERIODS",
    );
    year["endDate"] = json!("2027-06-30T00:00:00Z");
    post(&mut db, "entities/academic-years/save", year).unwrap();
    let updated = participation(&db);
    assert_eq!(
        updated["revision"],
        adjusted["revision"].as_u64().unwrap() + 1
    );
    assert!(
        updated["endedAt"]
            .as_str()
            .unwrap()
            .starts_with("2027-07-01")
    );
}

#[edaya_foundation::scenario]
fn academic_periods_are_inclusive_and_cannot_be_reparented_or_deleted_after_publication() {
    let mut db = curriculum_school();
    let path = "commands/create-academic-period";
    let mut term = json!({"id":"p2","schoolId":"eden","academicYearId":"y1","type":"trimester","name":"Term 2","isPublished":false,"startDate":"2026-12-31","endDate":"2027-04-01"});
    denied(&mut db, path, term.clone(), "ACADEMIC_PERIOD_OVERLAP");
    term["startDate"] = json!("2027-01-01");
    term["endDate"] = json!("2027-09-01");
    denied(&mut db, path, term.clone(), "ACADEMIC_PERIOD_OUTSIDE_YEAR");
    term["endDate"] = json!("2027-04-01");
    post(&mut db, path, term.clone()).unwrap();
    term["academicYearId"] = json!("y2");
    denied(&mut db, path, term, "ACADEMIC_PERIOD_PARENT_IMMUTABLE");
    let published = post(
        &mut db,
        "commands/publish-academic-period",
        json!({"academicPeriodId":"p2"}),
    )
    .unwrap();
    assert_eq!(published["isPublished"], true);
    denied(
        &mut db,
        "entities/academic-periods/delete",
        json!({"id":"p2"}),
        "ACADEMIC_PERIOD_NOT_DRAFT",
    );
}

#[edaya_foundation::scenario]
fn existing_enrollments_and_offerings_prevent_destructive_catalog_changes() {
    let mut db = curriculum_school();
    denied(
        &mut db,
        "entities/subject-categories/delete",
        json!({"id":"languages"}),
        "SUBJECT_CATEGORY_IN_USE",
    );
    denied(
        &mut db,
        "entities/grade-levels/delete",
        json!({"id":"g0"}),
        "GRADE_LEVEL_HAS_SUBJECTS",
    );
    denied(
        &mut db,
        "commands/remove-class-group",
        json!({"classGroupId":"a"}),
        "CLASS_GROUP_HAS_DEPENDENCIES",
    );
    denied(
        &mut db,
        "commands/remove-subject",
        json!({"subjectId":"literature"}),
        "CLASS_SUBJECT_HAS_DEPENDENCIES",
    );
    let mut class = request(&mut db, "GET", "entities/class-groups/a", json!({})).unwrap();
    class["gradeLevelId"] = json!("g1");
    denied(
        &mut db,
        "commands/create-class-group",
        class,
        "CLASS_GROUP_CURRICULUM_PLACEMENT_IMMUTABLE",
    );
    let edited = post(
        &mut db,
        "commands/update-class-group-configuration",
        json!({"classGroupId":"a","name":"West","capacity":3}),
    )
    .unwrap();
    assert_eq!(edited["capacity"], 3);
    post(
        &mut db,
        "commands/enroll-student",
        json!({"id":"e2","studentId":"s2","classGroupId":"a"}),
    )
    .unwrap();
    denied(
        &mut db,
        "commands/update-class-group-configuration",
        json!({"classGroupId":"a","capacity":1}),
        "CLASS_GROUP_CAPACITY_BELOW_ENROLLMENTS",
    );
    assert_eq!(
        request(&mut db, "GET", "entities/class-groups/a", json!({})).unwrap()["capacity"],
        3
    );
    assert_eq!(count_rows(&db, "class_subjects WHERE class='a'"), 1);
}

#[edaya_foundation::scenario]
fn a_class_that_was_never_used_goes_with_the_subjects_of_its_level() {
    let mut db = curriculum_school();
    let remove = "commands/remove-class-group";
    db.execute_batch("INSERT INTO subject_matters(doc) VALUES(json_object('id','verbs','subjectId','literature','name','Verbs','shortName','Verbs','sequenceOrder',1,'progressWeight',1,'createdAt','2026-09-01T00:00:00Z'))").unwrap();
    let mut class = request(&mut db, "GET", "entities/class-groups/a", json!({})).unwrap();
    class["id"] = json!("spare");
    class["name"] = json!("Spare");
    post(&mut db, "commands/create-class-group", class).unwrap();
    let given = count_rows(&db, "class_subjects WHERE class='spare'");
    assert!(given > 0);
    let chapters = "class_subject_matters m JOIN class_subjects s ON s.id=m.doc->>'$.classSubjectId' WHERE s.class='spare'";
    assert!(count_rows(&db, chapters) > 0);
    let code = "CLASS_GROUP_HAS_DEPENDENCIES";
    denied(&mut db, remove, json!({"classGroupId":"spare"}), code);
    // A class in use keeps every subject, the unused ones too.
    let used = count_rows(&db, "class_subjects WHERE class='a'");
    denied(
        &mut db,
        remove,
        json!({"classGroupId":"a","withSubjects":true}),
        code,
    );
    assert_eq!(count_rows(&db, "class_subjects WHERE class='a'"), used);
    // So does a class in which a lesson was given on a chapter.
    db.execute_batch("INSERT INTO class_subject_progress(doc) SELECT json_object('id','p1','lessonSessionId',(SELECT id FROM lessons LIMIT 1),'classSubjectMatterId',m.id,'completed',json('true')) FROM class_subject_matters m JOIN class_subjects s ON s.id=m.doc->>'$.classSubjectId' WHERE s.class='spare' LIMIT 1").unwrap();
    assert_eq!(count_rows(&db, "class_subject_progress WHERE id='p1'"), 1);
    let whole = json!({"classGroupId":"spare","withSubjects":true});
    denied(&mut db, remove, whole.clone(), code);
    assert_eq!(count_rows(&db, "class_subjects WHERE class='spare'"), given);
    assert!(count_rows(&db, chapters) > 0);
    db.execute_batch("DELETE FROM class_subject_progress WHERE id='p1'")
        .unwrap();
    post(&mut db, remove, whole).unwrap();
    assert_eq!(count_rows(&db, "class_subjects WHERE class='spare'"), 0);
    assert_eq!(count_rows(&db, "classes WHERE id='spare'"), 0);
}

#[edaya_foundation::scenario]
fn making_an_optional_subject_required_updates_the_whole_roster_or_rolls_back() -> Result<()> {
    let mut db = curriculum_school();
    let edit = "commands/update-subject";
    let request = |revision: u32| json!({"subjectId":"literature","isOptional":false,"expectedParticipationRevisions":{"literature-a":revision}});
    denied(
        &mut db,
        edit,
        request(1),
        "SUBJECT_PARTICIPATION_REVISION_CONFLICT",
    );
    db.execute_batch("CREATE TEMP TRIGGER stop_roster BEFORE INSERT ON subject_enrollments BEGIN SELECT RAISE(ABORT,'roster failure'); END;").unwrap();
    assert_eq!(post(&mut db, edit, request(0)), Err(Error::Storage));
    assert_eq!(
        count_rows(
            &db,
            "subjects WHERE id='literature' AND doc->>'$.isOptional'=1"
        ),
        1
    );
    assert_eq!(count_rows(&db, "subject_enrollments"), 0);
    db.execute_batch("DROP TRIGGER stop_roster").unwrap();
    assert_eq!(post(&mut db, edit, request(0))?["isOptional"], false);
    assert_eq!(
        count_rows(
            &db,
            "subject_enrollments WHERE offering='literature-a' AND placement='e1'"
        ),
        1
    );
    // Both the policy change and the new participation advance the roster.
    let mut revert = request(1);
    revert["isOptional"] = json!(true);
    denied(
        &mut db,
        edit,
        revert.clone(),
        "SUBJECT_PARTICIPATION_REVISION_CONFLICT",
    );
    revert["expectedParticipationRevisions"]["literature-a"] = json!(2);
    assert_eq!(post(&mut db, edit, revert)?["isOptional"], true);
    Ok(())
}

#[edaya_foundation::scenario]
fn retiring_a_discipline_protects_existing_subjects_and_prevents_new_assignments() -> Result<()> {
    let mut db = curriculum_school();
    let discipline = "commands/configure-academic-discipline";
    let edit = "commands/update-subject";
    let create = "commands/configure-subject";
    let label = |active: bool| json!({"id":"humanities","name":"Humanities","isActive":active});
    post(&mut db, discipline, label(true))?;
    post(
        &mut db,
        edit,
        json!({"subjectId":"literature","disciplineId":"humanities"}),
    )?;
    post(&mut db, discipline, label(false))?;
    let renamed = post(
        &mut db,
        edit,
        json!({"subjectId":"literature","name":"Modern literature"}),
    )?;
    assert_eq!(renamed["disciplineId"], "humanities");
    let history = json!({"id":"history","name":"History","gradeLevelId":"g0","academicYearId":"y1","categoryId":"languages","disciplineId":"humanities","classSubjectIdsByClassGroupId":{"a":"history-a"}});
    denied(&mut db, create, history.clone(), "DISCIPLINE_INACTIVE");
    assert_eq!(count_rows(&db, "subjects WHERE id='history'"), 0);
    post(&mut db, discipline, label(true))?;
    let mut collision = history.clone();
    collision["classSubjectIdsByClassGroupId"]["a"] = json!("literature-a");
    denied(&mut db, create, collision, "DUPLICATE_ID");
    assert_eq!(count_rows(&db, "subjects WHERE id='history'"), 0);
    post(&mut db, create, history)?;
    assert_eq!(
        count_rows(
            &db,
            "class_subjects WHERE id='history-a' AND subject='history' AND class='a'"
        ),
        1
    );
    Ok(())
}

const SAVE_CLASS: &str = "commands/create-class-group";

fn class_in(year: &str) -> Value {
    json!({"id":"west","schoolId":"eden","academicYearId":year,"gradeLevelId":"g2","name":"West"})
}

fn enrolled_class() -> Database {
    let mut db = fee_school(true);
    post(&mut db, SAVE_CLASS, class_in("y1")).unwrap();
    post(
        &mut db,
        "commands/enroll-student",
        json!({"studentId":"s2","classGroupId":"west","id":"e2"}),
    )
    .unwrap();
    assert_eq!(count_rows(&db, "class_subjects WHERE class='west'"), 0);
    db
}

// Include both years and the school-wide queues, even if an edit moves a row.
fn placement_state(db: &Database) -> [String; 8] {
    [
        "classes",
        "enrollments",
        "class_subjects",
        "subject_enrollments",
        "fee_runs",
        "command_outbox",
        "message_deliveries",
        "notification_outbox",
    ]
    .map(|table| {
        let columns = edaya_foundation::columns(db, table).join(",");
        let sql =
            format!("SELECT json_group_array(json_array({columns}) ORDER BY rowid) FROM {table}");
        db.query_row(&sql, [], |r| r.get(0)).unwrap()
    })
}

#[edaya_foundation::scenario]
fn an_enrollment_can_still_close_after_a_rejected_class_year_change() {
    let close = |db: &mut Database| {
        post(
            db,
            "commands/close-enrollment",
            json!({"enrollmentId":"e2","endedAt":"2026-09-02T08:30:00Z","endReason":"withdrawn"}),
        )
        .unwrap()
    };
    let control = close(&mut enrolled_class());
    assert_eq!(control["status"], "closed");
    let mut db = enrolled_class();
    let reject_move = |db: &mut Database| {
        let before = placement_state(db);
        let (status, body) = edaya_http::response(post(db, SAVE_CLASS, class_in("y2")));
        assert_eq!(status, 409, "{body}");
        // BusinessRuleViolationResponse requires a code and message.
        assert_eq!(body["code"], "CLASS_GROUP_HAS_DEPENDENCIES");
        assert!(body["message"].as_str().is_some_and(|m| !m.is_empty()));
        assert!(body.get("details").is_none_or(Value::is_object));
        edaya_foundation::observe(json!({"status":status,"response":body}));
        assert_eq!(placement_state(db), before);
    };
    reject_move(&mut db);
    assert_eq!(close(&mut db), control);
    reject_move(&mut db);
}

#[edaya_foundation::scenario]
fn the_class_year_diagnostic_counts_mismatched_enrollments() {
    let db = enrolled_class();
    let mismatches = || -> i64 {
        db.query_row(
            include_str!("../../../../tooling/diagnostics/class-year-mismatches.sql"),
            [],
            |r| r.get(0),
        )
        .unwrap()
    };
    assert_eq!(mismatches(), 0);
    db.execute(
        "UPDATE classes SET doc=json_set(doc,'$.academicYearId','y2') WHERE id='west'",
        [],
    )
    .unwrap();
    assert_eq!(mismatches(), 1);
}

#[edaya_foundation::scenario]
fn a_same_year_grade_change_rolls_back_with_its_offerings_and_billing_work() {
    let mut db = enrolled_class();
    let mut edit = class_in("y1");
    edit["gradeLevelId"] = json!("g0");
    let before = placement_state(&db);
    db.execute_batch(
        "CREATE TRIGGER reject_billing AFTER INSERT ON fee_runs
         BEGIN SELECT RAISE(ABORT,'storage'); END;",
    )
    .unwrap();
    assert_eq!(post(&mut db, SAVE_CLASS, edit.clone()), Err(Error::Storage));
    assert_eq!(placement_state(&db), before);

    db.execute_batch("DROP TRIGGER reject_billing").unwrap();
    let mut saved = post(&mut db, SAVE_CLASS, edit).unwrap();
    assert_eq!(saved["gradeLevelId"], "g0");
    assert_eq!(count_rows(&db, "class_subjects WHERE class='west'"), 1);
    assert_eq!(
        count_rows(
            &db,
            "fee_runs WHERE doc->>'$.trigger'='class_grade_changed'"
        ),
        1
    );
    saved["academicYearId"] = json!("y2");
    denied(
        &mut db,
        SAVE_CLASS,
        saved,
        "CLASS_GROUP_CURRICULUM_PLACEMENT_IMMUTABLE",
    );
}

#[edaya_foundation::scenario]
fn class_year_changes_require_access_to_both_years_before_disclosing_dependencies() {
    let mut db = enrolled_class();
    db.execute_batch("UPDATE school SET doc=json_remove(doc,'$.ownerSubjectId')")
        .unwrap();
    let grant = |year: &str| {
        json!({"permission":"SCHOOL_CONFIGURE","source":"manual","academicYearId":year,
            "scopes":[{"kind":"class_group","classGroupId":"west"}]})
    };
    for year in ["y1", "y2"] {
        db.execute(
            "UPDATE profiles SET doc=json_set(doc,'$.grants',json(?)) WHERE kind='staff'",
            [json!([grant(year)]).to_string()],
        )
        .unwrap();
        assert_eq!(
            post(&mut db, SAVE_CLASS, class_in("y2")),
            Err(Error::Forbidden)
        );
    }
    db.execute(
        "UPDATE profiles SET doc=json_set(doc,'$.grants',json(?)) WHERE kind='staff'",
        [json!([grant("y1"), grant("y2")]).to_string()],
    )
    .unwrap();
    denied(
        &mut db,
        SAVE_CLASS,
        class_in("y2"),
        "CLASS_GROUP_HAS_DEPENDENCIES",
    );
}

#[edaya_foundation::scenario]
fn an_unused_class_can_move_and_its_new_roster_still_limits_capacity() {
    let mut db = curriculum_school();
    post(&mut db, SAVE_CLASS, class_in("y1")).unwrap();
    assert_eq!(
        post(&mut db, SAVE_CLASS, class_in("y2")).unwrap()["academicYearId"],
        "y2"
    );
    post(&mut db, SAVE_CLASS, class_in("y1")).unwrap();
    for student in ["s2", "s3"] {
        post(
            &mut db,
            "commands/enroll-student",
            json!({"studentId":student,"classGroupId":"west","id":format!("e-{student}")}),
        )
        .unwrap();
    }
    let mut too_small = class_in("y2");
    too_small["capacity"] = json!(1);
    denied(
        &mut db,
        SAVE_CLASS,
        too_small,
        "CLASS_GROUP_CAPACITY_BELOW_ENROLLMENTS",
    );
}
