use super::*;

#[edaya_foundation::scenario]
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
    let exists = |db: &Database, id: &str| {
        db.query_row(
            "SELECT EXISTS(SELECT 1 FROM lessons WHERE id=?)",
            [id],
            |r| r.get::<_, i64>(0).map(|v| v != 0),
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

#[edaya_foundation::scenario]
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

#[edaya_foundation::scenario]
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

#[edaya_foundation::scenario]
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

#[edaya_foundation::scenario]
fn deleting_a_weekly_lesson_removes_coming_lessons_and_keeps_used_ones() {
    let mut db = school();
    let schedule = json!({"id":"weekly","classGroupId":"a","classSubjectId":"literature-a","schoolId":"eden","title":"Reading","isRecurring":true,"dayOfWeek":"monday","startTime":"14:00","endTime":"15:00"});
    post(&mut db, "commands/create-schedule", schedule).unwrap();
    let rows = post(
        &mut db,
        "commands/materialize-schedule",
        json!({"scheduleId":"weekly"}),
    )
    .unwrap();
    assert!(rows.as_array().unwrap().len() > 20);
    db.execute("UPDATE lessons SET doc=json_set(doc,'$.sessionNote','Bring the atlas') WHERE id='weekly:2027-03-08'", []).unwrap();
    let past = count_rows(
        &db,
        "lessons WHERE julianday(doc->>'$.startsAt')<=julianday('2026-09-02T12:00:00Z')",
    );
    post(&mut db, "entities/schedules/delete", json!({"id":"weekly"})).unwrap();
    assert_eq!(count_rows(&db, "schedules WHERE id='weekly'"), 0);
    assert_eq!(count_rows(&db, "lessons WHERE id='weekly:2027-03-08'"), 1);
    assert_eq!(
        count_rows(&db, "lessons WHERE doc->>'$.scheduleId'='weekly'"),
        past + 1
    );
}

#[edaya_foundation::scenario]
fn a_strict_school_refuses_a_weekly_lesson_when_the_teacher_is_taken() {
    let mut db = school();
    copy_class(&db, "b2", "b2");
    db.execute_batch("UPDATE school SET doc=json_set(doc,'$.enforceScheduleConflicts',json('true'));
        INSERT INTO class_subjects(doc) SELECT json_set(doc,'$.id','literature-b2','$.classGroupId','b2') FROM class_subjects WHERE id='literature-a';
        INSERT INTO teacher_assignments(doc) SELECT json_set(doc,'$.id','lit-b2','$.classSubjectId','literature-b2') FROM teacher_assignments WHERE id='lit-a'").unwrap();
    let mut weekly = |id: &str, class: &str, start: &str, end: &str| {
        post(&mut db, "commands/create-schedule", json!({"id":id,"classGroupId":class,"classSubjectId":format!("literature-{class}"),"schoolId":"eden","title":"Reading","isRecurring":true,"dayOfWeek":"monday","startTime":start,"endTime":end})).unwrap();
        post(
            &mut db,
            "commands/materialize-schedule",
            json!({"scheduleId":id}),
        )
    };
    assert!(weekly("one", "a", "14:00", "15:00").is_ok());
    assert!(matches!(
        weekly("two", "b2", "14:30", "15:30"),
        Err(Error::Conflict("SCHEDULE_CONFLICT", _))
    ));
    assert!(weekly("three", "b2", "15:00", "16:00").is_ok());
}

#[edaya_foundation::scenario]
fn crowded_school_week_preserves_shared_teacher_and_reports_shortfalls() {
    let mut db = school();
    for day in ["monday", "tuesday", "wednesday", "thursday"] {
        for hour in 8..12 {
            if day == "monday" && hour == 8 {
                continue;
            }
            db.execute("INSERT INTO period_definitions(doc) SELECT json_set(doc,'$.id',?1,'$.dayOfWeek',?2,'$.startTime',?3,'$.endTime',?4,'$.order',CAST(?5 AS INTEGER)) FROM period_definitions WHERE id='pd1'",
                edaya_foundation::params![format!("{day}-{hour}"),day,format!("{hour:02}:00"),format!("{:02}:00",hour+1),hour]).unwrap();
        }
    }
    for n in 1..5 {
        db.execute("INSERT INTO subjects(doc) SELECT json_set(doc,'$.id',?1) FROM subjects WHERE id='literature'",[format!("subject-{n}")]).unwrap();
    }
    for id in ["a", "d", "e", "f", "g", "h", "i", "j", "k", "l"] {
        if id != "a" {
            copy_class(&db, id, id);
            db.execute("INSERT INTO class_subjects(doc) SELECT json_set(doc,'$.id','literature-'||?1,'$.classGroupId',?1) FROM class_subjects WHERE id='literature-a'",[id]).unwrap();
            db.execute("INSERT INTO teacher_assignments(doc) SELECT json_set(doc,'$.id','lit-'||?1,'$.classSubjectId','literature-'||?1) FROM teacher_assignments WHERE id='lit-a'",[id]).unwrap();
        }
        for n in 1..5 {
            db.execute("INSERT INTO class_subjects(doc) SELECT json_set(doc,'$.id',?1||'-'||?2,'$.classGroupId',?2,'$.subjectId',?1) FROM class_subjects WHERE id='literature-a'",[&format!("subject-{n}"),id]).unwrap();
        }
    }
    let request = json!({"academicYearId":"y1","startDate":"2027-03-01","endDate":"2027-03-05",
        "options":{"allowUnassignedTeacherPlacements":true,"enforceWorkloadFulfillment":false}});
    let schedule = post(&mut db, "commands/generate-school-timetable", request).unwrap();
    let groups = schedule["classGroups"].as_array().unwrap();
    assert_eq!(groups.len(), 10);
    let mut occupied = std::collections::HashSet::new();
    for group in groups {
        let rows = group["sessions"].as_array().unwrap();
        assert!(!group["unmetWorkloads"].as_array().unwrap().is_empty());
        assert_eq!(rows.len(), 16);
        for row in rows {
            if row["timetableTeacherIds"] == json!(["teacher-id"]) {
                assert!(occupied.insert(row["startsAt"].as_str().unwrap()));
            }
        }
    }
    assert_eq!(occupied.len(), 16);
}

#[edaya_foundation::scenario]
fn a_subject_with_no_weekly_lesson_is_left_out_and_needs_no_teacher() {
    let mut db = school();
    db.execute_batch("INSERT INTO subjects(doc) SELECT json_set(doc,'$.id','music','$.name','Music') FROM subjects WHERE id='literature';
        INSERT INTO class_subjects(doc) SELECT json_set(doc,'$.id','music-a','$.subjectId','music') FROM class_subjects WHERE id='literature-a'").unwrap();
    let mut plan = |music: Option<u32>| {
        let mut weekly = json!({"literature-a":1});
        if let Some(n) = music {
            weekly["music-a"] = json!(n);
        }
        post(
            &mut db,
            "commands/generate-school-timetable",
            json!({"academicYearId":"y1","classGroupIds":["a"],"startDate":"2027-03-01","endDate":"2027-03-05","placementParameters":{"periodsPerWeekByClassSubjectId":weekly}}),
        )
    };
    for music in [None, Some(1)] {
        assert!(matches!(
            plan(music),
            Err(Error::Conflict("TIMETABLE_TEACHER_ASSIGNMENT_REQUIRED", _))
        ));
    }
    let made = plan(Some(0)).unwrap();
    let sessions = made["classGroups"][0]["sessions"].as_array().unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0]["classSubjectId"], "literature-a");
}

#[edaya_foundation::scenario]
fn worker_plan_rechecks_access_and_rejects_stale_replacements() -> Result<()> {
    use edaya_application::timetable::Snapshot;
    use edaya_http::timetable_generation::{commit, prepare};
    let db = school();
    let platform = platform_db();
    let platform = edaya_sqlite::platform::PlatformStore::new(FixtureSql(&platform));
    let school = SchoolId::new("eden")?;
    let store = Store::open(FixtureSql(&db), &school)?;
    let at = "2026-09-01T08:30:00Z".parse().unwrap();
    let request = || -> Result<SchoolRequest> {
        Ok(SchoolRequest {
            policy: Some(Box::new(edaya_platform::services::capabilities(
                &platform, &school,
            )?)),
            school: school.clone(),
            principal: Principal {
                subject: SubjectId::new("owner")?,
                assurance: Assurance::Verified,
                teacher_scope: None,
            },
            actor: Some(ActorId::new("staff-id")?),
            kind: Some(Kind::Staff),
            year: Some(YearId::new("y1")?),
            method: "POST".into(),
            path: "/core/commands/generate-class-group-timetable".into(),
            body: json!({"academicYearId":"y1","classGroupId":"a",
                "startDate":"2027-03-01T00:00:00Z","endDate":"2027-03-08",
                "options":{"preferredPeriodDefinitionIds":["pd2","pd1"]},
                "placementParameters":{"periodsPerWeekByClassSubjectId":{"literature-a":1,"other":3}}}),
        })
    };
    let snapshot = || -> Result<Snapshot> {
        let data = prepare(&store, request()?, at)?;
        Ok(serde_json::from_slice(&serde_json::to_vec(&data).unwrap()).unwrap())
    };
    let plan = snapshot()?;
    let lessons: Vec<_> = plan
        .input
        .plan(at, edaya_sqlite::generate_id)?
        .class_groups
        .into_iter()
        .map(|c| c.sessions)
        .collect();
    let count = || {
        db.query_row(
            "SELECT count(*) FROM lessons WHERE doc->>'$.timetableGenerated'=1",
            [],
            |r| r.get::<_, i64>(0),
        )
        .unwrap()
    };
    assert_eq!(count(), 0);
    let mut suspended = request()?;
    suspended.policy.as_mut().unwrap().active = false;
    assert_eq!(
        commit(&store, suspended, at, &plan.revision, &lessons),
        Err(Error::Suspended)
    );
    let mut invalid = request()?;
    invalid.actor = Some(ActorId::new("other")?);
    assert_eq!(
        commit(&store, invalid, at, &plan.revision, &lessons),
        Err(Error::Forbidden)
    );
    assert_eq!(count(), 0);
    edaya_foundation::atomic(&db, |tx| {
        commit(
            &Store::open(FixtureSql(tx), &school)?,
            request()?,
            at,
            &plan.revision,
            &lessons,
        )?;
        Ok(())
    })?;
    assert_eq!(count(), 2);

    // A second solver that started from the same snapshot cannot win a second time.
    assert!(matches!(
        commit(&store, request()?, at, &plan.revision, &lessons),
        Err(Error::Conflict("TIMETABLE_INPUT_CHANGED", _))
    ));
    let replacement = snapshot()?;
    assert!(replacement.input.lessons.is_empty());
    db.execute(
        "UPDATE lessons SET doc=json_set(doc,'$.displayLabel','Edited') WHERE id=?",
        [lessons[0][0].id.as_str()],
    )
    .unwrap();
    assert!(matches!(
        commit(&store, request()?, at, &replacement.revision, &lessons),
        Err(Error::Conflict("TIMETABLE_INPUT_CHANGED", _))
    ));
    let replacement = snapshot()?;
    db.execute("INSERT INTO teacher_workflow_states(doc) VALUES(json_object('workflow','lesson','targetId',?))",
        [lessons[0][0].id.as_str()]).unwrap();
    assert!(matches!(
        commit(&store, request()?, at, &replacement.revision, &lessons),
        Err(Error::Conflict("TIMETABLE_INPUT_CHANGED", _))
    ));
    assert_eq!(snapshot()?.input.lessons[0].display_label, "Edited");
    assert_eq!(count(), 2);
    Ok(())
}

#[edaya_foundation::scenario]
fn generation_rolls_back_previous_batches_on_late_storage_failure() {
    let mut db = school();
    for hour in 9..14 {
        db.execute("INSERT INTO period_definitions(doc) SELECT json_set(doc,'$.id',?1,'$.startTime',?2,'$.endTime',?3,'$.order',CAST(?4 AS INTEGER)) FROM period_definitions WHERE id='pd1'",
            edaya_foundation::params![format!("pd-{hour}"),format!("{hour:02}:00"),format!("{:02}:00",hour+1),hour]).unwrap();
    }
    let request = json!({"academicYearId":"y1","classGroupId":"a","startDate":"2026-09-01","endDate":"2027-08-31",
        "options":{"generationMode":"free","minDayGapSameSubject":0},
        "placementParameters":{"periodsPerWeekByClassSubjectId":{"literature-a":6}}});
    let path = "commands/generate-class-group-timetable";
    let original = post(&mut db, path, request.clone()).unwrap();
    assert!(original["sessions"].as_array().unwrap().len() > 256);
    db.execute_batch(
        "CREATE TRIGGER reject_second_batch BEFORE INSERT ON lessons
        WHEN (SELECT count(*) FROM lessons WHERE doc->>'$.timetableGenerated'=1) >= 256
        BEGIN SELECT RAISE(ABORT,'late conflict'); END;",
    )
    .unwrap();
    assert_eq!(post(&mut db, path, request), Err(Error::Storage));
    let restored: String = db.query_row("SELECT json_group_array(id ORDER BY doc->>'$.startsAt') FROM lessons WHERE doc->>'$.timetableGenerated'=1",[],|r| r.get(0)).unwrap();
    let ids: Vec<_> = original["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| &row["id"])
        .collect();
    assert_eq!(
        serde_json::from_str::<Value>(&restored).unwrap(),
        json!(ids)
    );
}

#[edaya_foundation::scenario]
fn student_history_uses_the_requested_year_even_with_a_stale_class_filter() -> Result<()> {
    use edaya_sqlite::partition::Selector;
    let mut db = school();
    enroll(&mut db);
    post(&mut db, SUBMIT, submission())?;
    let input = json!({"classGroupId":"b","academicYearId":"y1","studentId":"s1",
        "startDate":"2026-09-01","endDate":"2026-09-30"});
    let path = "queries/get-student-session-history";
    let selector = Selector::from_request(&format!("/core/{path}"), &input, None);
    let year = selector.resolve(&FixtureSql(&db))?.unwrap();
    assert_eq!(year, "y1");
    let class = Selector::from_request("/core/queries/get-class-group-timetable", &input, None);
    assert_eq!(class.resolve(&FixtureSql(&db))?.as_deref(), Some("y2"));
    let history = family_read_at(
        &db,
        path,
        input,
        &year,
        "2026-10-31T08:30:00Z".parse().unwrap(),
    )?;
    let daily = history["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["kind"] == "daily")
        .unwrap();
    assert_eq!(daily["attendance"]["status"], "present");
    edaya_foundation::observe(json!([year, daily["attendance"]["status"]]));
    Ok(())
}

#[edaya_foundation::scenario]
fn only_accepting_the_current_school_proposal_adds_a_lesson() -> Result<()> {
    let mut db = school();
    let lessons = |db: &mut Database| post(db, "entities/lesson-sessions/list", json!({}));
    let before = lessons(&mut db)?;
    let run = "commands/generate-school-timetable";
    let mut input = json!({
        "academicYearId":"y1","startDate":"2027-03-01","endDate":"2027-03-05",
        "placementParameters":{"periodsPerWeekByClassSubjectId":{"literature-a":1}},
        "preview":true
    });
    let mut class = input.clone();
    class["classGroupId"] = json!("a");
    assert!(matches!(
        post(&mut db, "commands/generate-class-group-timetable", class),
        Err(Error::Invalid(_))
    ));
    let proposal = post(&mut db, run, input.clone())?;
    assert!(proposal["revision"].as_str().is_some_and(|v| !v.is_empty()));
    let proposed = &proposal["classGroups"][0]["sessions"][0];
    assert_eq!(proposed["classSubjectId"], "literature-a");
    input.as_object_mut().unwrap().remove("preview");
    input["expectedRevision"] = json!("stale");
    assert!(matches!(
        post(&mut db, run, input.clone()),
        Err(Error::Conflict("TIMETABLE_INPUT_CHANGED", _))
    ));
    assert_eq!(lessons(&mut db)?, before);
    input["expectedRevision"] = proposal["revision"].clone();
    let accepted = post(&mut db, run, input)?;
    let id = &accepted["classGroups"][0]["sessions"][0]["id"];
    let after = lessons(&mut db)?;
    let rows = after.as_array().unwrap();
    assert_eq!(rows.len(), before.as_array().unwrap().len() + 1);
    let stored = rows.iter().find(|row| row["id"] == *id).unwrap();
    assert_eq!(stored["classSubjectId"], "literature-a");
    assert_eq!(stored["startsAt"], proposed["startsAt"]);
    Ok(())
}

mod generation;
