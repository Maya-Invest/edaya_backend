use super::*;

fn language_course() -> Value {
    json!({"id":"french","academicYearId":"y1","gradeLevelId":"g0","name":"French","categoryId":"languages","classSubjectIdsByClassGroupId":{"a":"french-a"}})
}

#[edaya_foundation::scenario]
fn roundtrip_curriculum_copies_do_not_overwrite_grading_policy() {
    let mut db = curriculum_school();
    let mut subject = post(&mut db, "commands/configure-subject", language_course()).unwrap();
    let mut grade = request(&mut db, "GET", "entities/grade-levels/g0", json!({})).unwrap();
    grade["id"] = json!("new");
    grade["name"] = json!("New level");
    grade["gradingPolicies"] = json!([{"academicYearId":"y1","revision":65}]);
    grade["reportSettings"] = json!([{"academicYearId":"y1","revision":75}]);
    let new_grade = post(&mut db, "commands/configure-grade-level", grade).unwrap();
    for field in ["gradingPolicies", "reportSettings"] {
        assert!(new_grade[field].as_array().is_none_or(Vec::is_empty));
    }
    subject["id"] = json!("second");
    subject["gradeLevelId"] = json!("new");
    subject["reportModuleId"] = Value::Null;
    let saved = post(&mut db, "commands/configure-subject", subject.clone()).unwrap();
    assert_eq!(saved["gradeLevelId"], "new");
    subject["schoolId"] = json!("other");
    assert_eq!(
        post(&mut db, "commands/configure-subject", subject),
        Err(Error::Forbidden)
    );
}

#[edaya_foundation::scenario]
fn new_compulsory_subject_includes_existing_students_and_rolls_back_failed_mirrors() {
    let mut db = curriculum_school();
    let cmd = "commands/configure-subject";
    db.execute_batch("CREATE TRIGGER fail_selection BEFORE INSERT ON subject_enrollments BEGIN SELECT RAISE(ABORT,'stop');END;").unwrap();
    assert_eq!(post(&mut db, cmd, language_course()), Err(Error::Storage));
    assert_eq!(count_rows(&db, "subjects WHERE id='french'"), 0);
    assert_eq!(count_rows(&db, "class_subjects WHERE subject='french'"), 0);
    assert_eq!(
        count_rows(
            &db,
            "grade_levels WHERE json_array_length(doc,'$.reportSettings')>0"
        ),
        0
    );
    db.execute_batch("DROP TRIGGER fail_selection").unwrap();
    post(&mut db, cmd, language_course()).unwrap();
    assert_eq!(
        count_rows(
            &db,
            "subject_enrollments WHERE offering='french-a' AND placement='e1' AND doc->>'$.source'='automatic'"
        ),
        1
    );
    assert_eq!(
        count_rows(
            &db,
            "class_subjects WHERE id='french-a' AND doc->>'$.participationRevision'=2"
        ),
        1
    );
    assert!(matches!(
        post(
            &mut db,
            "commands/remove-subject",
            json!({"subjectId":"french"})
        ),
        Err(Error::Conflict("CLASS_SUBJECT_HAS_DEPENDENCIES", _))
    ));
    let mut collision = language_course();
    collision["id"] = json!("italian");
    assert!(matches!(
        post(&mut db, cmd, collision),
        Err(Error::Conflict("DUPLICATE_ID", _))
    ));
    assert_eq!(count_rows(&db, "subjects WHERE id='italian'"), 0);
    let offer = "commands/set-class-subject-offered";
    let disable =
        json!({"classSubjectId":"french-a","isOffered":false,"expectedParticipationRevision":2});
    let row = post(&mut db, offer, disable.clone()).unwrap();
    assert_eq!(row["participationRevision"], 4);
    assert_eq!(
        count_rows(&db, "subject_enrollments WHERE offering='french-a'"),
        0
    );
    assert!(matches!(
        post(&mut db, offer, disable),
        Err(Error::Conflict(
            "SUBJECT_PARTICIPATION_REVISION_CONFLICT",
            _
        ))
    ));
    post(
        &mut db,
        "commands/remove-subject",
        json!({"subjectId":"french"}),
    )
    .unwrap();
    assert_eq!(count_rows(&db, "class_subjects WHERE id='french-a'"), 0);
}

#[edaya_foundation::scenario]
fn disabling_a_subject_respects_future_assessments_and_protected_sessions() {
    let mut db = curriculum_school();
    post(&mut db, "commands/configure-subject", language_course()).unwrap();
    let lesson = json!({"id":"upcoming","schoolId":"eden","classGroupId":"a","classSubjectId":"french-a","displayLabel":"French","createdAt":"2026-08-31T09:00:00.000Z","startsAt":"2026-09-01T09:00:00.000Z","endsAt":"2026-09-01T10:00:00.000Z"});
    db.execute("INSERT INTO lessons(doc) VALUES(?)", [lesson.to_string()])
        .unwrap();
    let offer = "commands/set-class-subject-offered";
    let disable =
        json!({"classSubjectId":"french-a","isOffered":false,"expectedParticipationRevision":2});
    assert!(matches!(
        post(&mut db, offer, disable.clone()),
        Err(Error::Conflict("SUBJECT_OFFERING_PROTECTED_LESSONS", _))
    ));
    db.execute_batch("UPDATE lessons SET doc=json_set(doc,'$.timetableGenerated',json('true')) WHERE id='upcoming'").unwrap();
    let event = json!({"id":"exam","classGroupId":"a","classSubjectId":"french-a","lessonSessionId":"upcoming"});
    db.execute(
        "INSERT INTO assessment_events(doc) VALUES(?)",
        [event.to_string()],
    )
    .unwrap();
    assert!(matches!(
        post(&mut db, offer, disable.clone()),
        Err(Error::Conflict("SUBJECT_OFFERING_FUTURE_ASSESSMENTS", _))
    ));
    assert_eq!(
        count_rows(&db, "subject_enrollments WHERE offering='french-a'"),
        1
    );
    db.execute_batch("DELETE FROM assessment_events WHERE id='exam'")
        .unwrap();
    post(&mut db, offer, disable).unwrap();
    assert_eq!(
        count_rows(
            &db,
            "lessons WHERE id='upcoming' AND doc->>'$.status'='cancelled'"
        ),
        1
    );
    assert_eq!(
        count_rows(&db, "subject_enrollments WHERE offering='french-a'"),
        0
    );
}
