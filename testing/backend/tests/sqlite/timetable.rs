use super::*;

#[test]
fn timetable_generation_keeps_referenced_lessons_and_rolls_back_replacement_on_late_failure() {
    let mut db = school();
    let generation = "commands/generate-class-group-timetable";
    let request = json!({"academicYearId":"y1","classGroupId":"a","startDate":"2027-03-01","endDate":"2027-03-08","placementParameters":{"periodsPerWeekByClassSubjectId":{"literature-a":1}}});
    let result = post(&mut db, generation, request.clone()).unwrap();
    let rows = result["sessions"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    let first = rows[0]["id"].as_str().unwrap();
    let second = rows[1]["id"].as_str().unwrap();
    db.execute("INSERT INTO school_resources(doc) VALUES(?)",[json!({"id":"lab","schoolId":"eden","name":"Lab","kind":"location","createdAt":"2026-09-01T00:00:00Z"}).to_string()]).unwrap();
    db.execute("INSERT INTO resource_allocations(doc) VALUES(?)",[json!({"id":"lab-a","lessonSessionId":first,"resourceId":"lab","createdAt":"2026-09-01T00:00:00Z"}).to_string()]).unwrap();
    db.execute_batch("CREATE TRIGGER reject_replacement BEFORE INSERT ON lessons BEGIN SELECT RAISE(ABORT,'late conflict'); END;").unwrap();
    assert_eq!(
        post(&mut db, generation, request.clone()),
        Err(Error::Storage)
    );
    let exists = |db: &Connection, id: &str| {
        db.query_row(
            "SELECT EXISTS(SELECT 1 FROM lessons WHERE id=?)",
            [id],
            |r| r.get::<_, bool>(0),
        )
        .unwrap()
    };
    assert!(exists(&db, first) && exists(&db, second));
    db.execute_batch("DROP TRIGGER reject_replacement").unwrap();
    let revised = post(&mut db, generation, request).unwrap();
    assert_eq!(revised["sessions"].as_array().unwrap().len(), 1);
    assert_eq!(revised["sessions"][0]["startsAt"], rows[1]["startsAt"]);
    assert!(exists(&db, first) && !exists(&db, second));
}

#[test]
fn subject_assignment_accepts_only_the_matching_class_hint() {
    let mut db = school();
    let path = "commands/assign-teacher";
    let mut command = json!({"id":"lit-a","teacherId":"teacher-id","academicYearId":"y1",
      "kind":"subject","classGroupId":"a","classSubjectId":"literature-a",
      "responsibility":null,"startsAt":null,"endsAt":null,"status":"active"});
    let saved = post(&mut db, path, command.clone()).unwrap();
    assert_eq!(saved["classSubjectId"], "literature-a");
    assert_eq!(saved["classGroupId"], "a");
    assert_eq!(
        request(
            &mut db,
            "GET",
            "entities/teacher-assignments/lit-a",
            json!({})
        )
        .unwrap(),
        saved
    );
    let class: Option<String> = db
        .query_row(
            "SELECT class FROM teacher_assignments WHERE id='lit-a'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(class.is_none());
    command["classGroupId"] = json!("unrelated");
    assert!(matches!(
        post(&mut db, path, command),
        Err(Error::Invalid(_))
    ));
}

#[test]
fn weekly_school_generation_reserves_one_teacher_across_classes_and_respects_closures() {
    let mut db = school();
    copy_class(&db, "d", "Class D");
    db.execute_batch("INSERT INTO class_subjects(doc) SELECT json_set(doc,'$.id','literature-d','$.classGroupId','d') FROM class_subjects WHERE id='literature-a';
    INSERT INTO teacher_assignments(doc) SELECT json_set(doc,'$.id','lit-d','$.classSubjectId','literature-d') FROM teacher_assignments WHERE id='lit-a';
    INSERT INTO period_definitions(doc) SELECT json_set(doc,'$.id','pd2','$.name','Monday 2','$.startTime','09:00','$.endTime','10:00','$.order',2) FROM period_definitions WHERE id='pd1';").unwrap();
    let run = "commands/generate-school-timetable";
    let mut q = json!({"academicYearId":"y1","startDate":"2027-03-01","endDate":"2027-03-05","placementParameters":{"periodsPerWeekByClassSubjectId":{"literature-a":1,"literature-d":1}}});
    let result = post(&mut db, run, q.clone()).unwrap();
    let groups = result["classGroups"].as_array().unwrap();
    assert_eq!(groups.len(), 2);
    assert_eq!(
        groups[0]["sessions"][0]["endsAt"],
        groups[1]["sessions"][0]["startsAt"]
    );
    for g in groups {
        assert_eq!(
            g["sessions"][0]["timetableTeacherIds"],
            json!(["teacher-id"])
        )
    }
    q["placementParameters"]["periodsPerWeekByClassSubjectId"]["literature-d"] = json!(2);
    assert!(matches!(
        post(&mut db, run, q.clone()),
        Err(Error::Conflict("TIMETABLE_WORKLOAD_UNSATISFIED", _))
    ));
    let event = json!({"id":"closed","schoolId":"eden","academicYearId":"y1","kind":"holiday","title":"Closed","startDate":"2027-03-01T00:00:00Z","endDate":"2027-03-01T00:00:00Z","scopeKind":"school","isNonSchoolDay":true,"createdAt":"2026-09-01T00:00:00Z"});
    db.execute(
        "INSERT INTO calendar_events(doc) VALUES(?)",
        [event.to_string()],
    )
    .unwrap();
    assert!(matches!(
        post(&mut db, run, q),
        Err(Error::Conflict("TIMETABLE_NO_TEACHING_SLOTS", _))
    ));
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM lessons WHERE doc->>'$.timetableGenerated'=1",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        2
    );
}

#[test]
fn recurring_schedules_skip_closures_and_keep_cancelled_exceptions() {
    let mut db = school();
    let event = json!({"id":"closed","schoolId":"eden","academicYearId":"y1","kind":"holiday","title":"Closed","startDate":"2027-03-01T00:00:00Z","endDate":"2027-03-01T00:00:00Z","scopeKind":"grade_level","scopeId":"g0","isNonSchoolDay":true,"createdAt":"2026-09-01T00:00:00Z"});
    db.execute(
        "INSERT INTO calendar_events(doc) VALUES(?)",
        [event.to_string()],
    )
    .unwrap();
    let schedule = json!({"id":"weekly","classGroupId":"a","classSubjectId":"literature-a","schoolId":"eden","title":"Reading","isRecurring":true,"dayOfWeek":"monday","startTime":"14:00","endTime":"15:00"});
    post(&mut db, "commands/create-schedule", schedule).unwrap();
    let materialize = "commands/materialize-schedule";
    let params = json!({"scheduleId":"weekly"});
    let out = post(&mut db, materialize, params.clone()).unwrap();
    let rows = out.as_array().unwrap();
    assert!(rows.len() >= 50);
    assert!(!rows.iter().any(|v| v["id"] == "weekly:2027-03-01"));
    post(
        &mut db,
        "commands/cancel-lesson-session",
        json!({"lessonSessionId":"weekly:2027-03-08"}),
    )
    .unwrap();
    let replay = post(&mut db, materialize, params).unwrap();
    assert_eq!(replay.as_array().unwrap().len() + 1, rows.len());
    assert!(
        !replay
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["id"] == "weekly:2027-03-08")
    );
}
