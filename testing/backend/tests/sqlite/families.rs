use super::*;

#[edaya_foundation::scenario]
fn family_reads_recheck_each_relationship_and_exclude_others_before_paging() {
    let mut db = school();
    enroll(&mut db);
    post(&mut db, SUBMIT, submission()).unwrap();
    let records = "entities/attendance-records/list";
    let sheets = "entities/attendance-sheets/list";
    let q = json!({"studentId":"s1","$offset":0,"$limit":1});
    let sq = json!({"id":{"$in":["daily:a:2026-09-02"]}});
    let choices = "guardian/child-choices";
    let read = |path: &str, payload: &Value| family_read(&db, path, payload.clone(), "y1");
    assert_eq!(
        read(choices, &json!({})).unwrap()["children"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(read(records, &q).unwrap()[0]["status"], "present");
    assert_eq!(
        read(records, &json!({"studentId":"s1","$offset":1})).unwrap(),
        json!([])
    );
    assert_eq!(
        family_read(&db, records, q.clone(), "y2").unwrap(),
        json!([])
    );
    assert_eq!(
        read(records, &json!({"studentId":"s3"})),
        Err(Error::Forbidden)
    );
    assert_eq!(read(sheets, &sq).unwrap()[0]["history"], json!([]));
    assert_eq!(read(sheets, &sq).unwrap()[0]["rosterStudentIds"], json!([]));
    db.execute("DELETE FROM guardian_links WHERE student='s1'", [])
        .unwrap();
    assert_eq!(read(records, &q), Err(Error::Forbidden));
    assert_eq!(
        read(records, &json!({"studentId":"s2"})).unwrap(),
        json!([])
    );
    assert_eq!(read(sheets, &sq).unwrap(), json!([]));
    let remaining = read(choices, &json!({})).unwrap();
    assert_eq!(remaining["children"].as_array().unwrap().len(), 1);
    assert_eq!(remaining["children"][0]["id"], "s2");
    assert_eq!(remaining["enrollments"], json!([]));
}

#[edaya_foundation::scenario]
fn staff_profile_revocation_does_not_disable_other_roles() {
    let mut db = school();
    let route = "commands/update-guardian-profile";
    let q = json!({"guardianId":"guardian-id","hasAccess":false,"phone":null});
    assert_eq!(
        family_read(&db, route, q.clone(), "y1"),
        Err(Error::Forbidden)
    );
    let saved = post(&mut db, route, q).unwrap();
    assert_eq!(saved["phone"], Value::Null);
    assert_eq!(saved["hasAccess"], false);
    assert_eq!(
        family_read(&db, "guardian/child-choices", json!({}), "y1"),
        Err(Error::Unauthorized)
    );
    enroll(&mut db);
    post(
        &mut db,
        route,
        json!({"guardianId":"guardian-id","hasAccess":true}),
    )
    .unwrap();
    assert_eq!(
        family_read(&db, "guardian/child-choices", json!({}), "y1").unwrap()["guardianId"],
        "guardian-id"
    );
}

#[edaya_foundation::scenario]
fn priorities_are_unique_per_child_and_family_reads_hide_other_contacts() {
    let mut db = school();
    db.execute_batch("INSERT INTO guardians(doc) SELECT json_set(doc,'$.id','extra','$.subjectId',NULL) FROM guardians WHERE id='guardian-id'").unwrap();
    let update = "commands/update-guardian-student-link";
    let link = "commands/link-guardian-to-student";
    assert_eq!(
        post(
            &mut db,
            link,
            json!({"guardianId":"extra","studentId":"s1","id":"early"})
        ),
        Err(Error::Forbidden)
    );
    assert_eq!(
        post(
            &mut db,
            update,
            json!({"guardianId":"guardian-id","studentId":"s1","canPickup":true})
        ),
        Err(Error::Forbidden)
    );
    enroll(&mut db);
    post(
        &mut db,
        update,
        json!({"guardianId":"guardian-id","studentId":"s1","emergencyContactPriority":1}),
    )
    .unwrap();
    let second = json!({"id":"extra-link","guardianId":"extra","studentId":"s1","emergencyContactPriority":1});
    assert!(matches!(
        post(&mut db, link, second.clone()),
        Err(Error::Conflict("DUPLICATE_EMERGENCY_PRIORITY", _))
    ));
    let contacts = "entities/guardian-links/list";
    let q = json!({"studentId":"s1"});
    assert_eq!(
        post(&mut db, contacts, q.clone())
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        1
    );
    post(
        &mut db,
        update,
        json!({"guardianId":"guardian-id","studentId":"s1","emergencyContactPriority":null}),
    )
    .unwrap();
    post(&mut db, link, second).unwrap();
    assert_eq!(
        post(&mut db, contacts, q.clone())
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let visible = family_read(&db, contacts, q, "y1").unwrap();
    assert_eq!(visible.as_array().unwrap().len(), 1);
    assert_eq!(visible[0]["guardianId"], "guardian-id");
}

#[edaya_foundation::scenario]
fn profile_creation_rolls_back_late_failure_and_checks_permissions_before_replay() {
    let mut db = school();
    let cmd = "commands/register-student";
    let input = json!({"schoolId":"eden","firstName":"Zoe","lastName":"Key","requestId":"test","identifier":"a-１"});
    db.execute_batch("CREATE TEMP TRIGGER reject_creation BEFORE INSERT ON command_audit BEGIN SELECT RAISE(ABORT,'audit failed'); END;").unwrap();
    assert_eq!(post(&mut db, cmd, input.clone()), Err(Error::Storage));
    assert_counts(&db, 0);
    let count = |db: &Database| {
        db.query_row(
            "SELECT count(*) FROM students WHERE identifier_key='a-1'",
            [],
            |row| row.get::<_, i64>(0),
        )
        .unwrap()
    };
    assert_eq!(count(&db), 0);
    db.execute_batch("DROP TRIGGER reject_creation").unwrap();
    let mut mobile = input.clone();
    mobile["sendAccountInvitation"] = json!(true);
    assert!(post(&mut db, cmd, mobile.clone()).is_err());
    mobile["sendAccountInvitation"] = json!(false);
    let created = post(&mut db, cmd, mobile).unwrap();
    assert_eq!(created["identifier"], "A-1");
    assert_eq!(post(&mut db, cmd, input.clone()).unwrap(), created);
    assert_eq!(count(&db), 1);
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM command_audit WHERE action='human-created'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
    db.execute(
        "UPDATE profiles SET doc=json_set(doc,'$.grants',json('[]')) WHERE kind='staff'",
        [],
    )
    .unwrap();
    assert_eq!(post(&mut db, cmd, input), Err(Error::Forbidden));
    assert_eq!(
        post(
            &mut db,
            "commands/register-guardian",
            json!({"schoolId":"eden","firstName":"Lee","lastName":"Key","requestId":"other"})
        ),
        Err(Error::Forbidden)
    );
}

#[edaya_foundation::scenario]
fn guardian_class_lookup_requires_a_linked_enrollment_in_the_selected_year() {
    let mut db = school();
    let path = "entities/class-groups/a";
    let timetable = "queries/get-class-group-timetable";
    let range = json!({"classGroupId":"a","startDate":"2026-09-01","endDate":"2026-09-07"});
    assert_eq!(
        family_read(&db, timetable, range.clone(), "y1"),
        Err(Error::Forbidden)
    );
    assert_eq!(family_read(&db, path, json!({}), "y1"), Err(Error::Missing));
    enroll(&mut db);
    assert_eq!(
        family_read(&db, timetable, range.clone(), "y1").unwrap()["events"],
        json!([])
    );
    assert_eq!(
        family_read(&db, timetable, range.clone(), "y2"),
        Err(Error::Forbidden)
    );
    assert_eq!(family_read(&db, path, json!({}), "y1").unwrap()["id"], "a");
    assert_eq!(family_read(&db, path, json!({}), "y2"), Err(Error::Missing));
    db.execute("DELETE FROM guardian_links", []).unwrap();
    assert_eq!(family_read(&db, path, json!({}), "y1"), Err(Error::Missing));
    assert_eq!(
        family_read(&db, timetable, range, "y1"),
        Err(Error::Forbidden)
    );
}

#[edaya_foundation::scenario]
fn guardian_timetable_uses_the_school_day_and_prefers_explicit_assessment_times() {
    let mut db = school();
    enroll(&mut db);
    // The day spans two UTC dates. A linked assessment follows its lesson only
    // if it has no time of its own and belongs to the same class.
    db.execute_batch(r#"
        UPDATE school SET doc=json_set(doc,'$.timeZone','America/Toronto');
        INSERT INTO lessons(doc) VALUES
          ('{"id":"open","classGroupId":"a","displayLabel":"Opening","startsAt":"2026-09-03T00:00:00-04:00","endsAt":"2026-09-03T05:00:00Z"}'),
          ('{"id":"next","classGroupId":"a","displayLabel":"Tomorrow","startsAt":"2026-09-04T04:00:00Z","endsAt":"2026-09-04T05:00:00Z"}');
        INSERT INTO assessment_events(doc) VALUES
          ('{"id":"linked","classGroupId":"a","lessonSessionId":"open","title":"Linked"}'),
          ('{"id":"wrong-class","classGroupId":"b","lessonSessionId":"open","title":"Other class"}'),
          ('{"id":"homework","classGroupId":"a","lessonSessionId":"open","kind":"homework","title":"Homework"}'),
          ('{"id":"due","classGroupId":"a","lessonSessionId":"open","dueAt":"2026-09-03T08:00:00Z","title":"Due"}'),
          ('{"id":"earlier","classGroupId":"a","lessonSessionId":"open","startsAt":"2026-09-03T03:59:00Z","endsAt":"2026-09-03T04:30:00Z","title":"Earlier"}'),
          ('{"id":"timed","classGroupId":"a","lessonSessionId":"next","startsAt":"2026-09-04T03:30:00Z","endsAt":"2026-09-04T04:00:00Z","title":"Timed"}'),
          ('{"id":"tomorrow","classGroupId":"a","lessonSessionId":"next","title":"Tomorrow"}');
        INSERT INTO message_deliveries(doc) VALUES
          ('{"id":"elsewhere","schoolId":"other","subjectId":"owner","recipientKind":"guardian","recipientId":"guardian-id","createdAt":"2026-09-01","status":"sent"}');
    "#).unwrap();
    let home = family_read(
        &db,
        "queries/get-guardian-home",
        json!({"studentId":"s1","academicYearId":"y1","day":"2026-09-03"}),
        "y1",
    )
    .unwrap();
    let events = home["events"].as_array().unwrap();
    assert_eq!(
        events
            .iter()
            .map(|e| e["id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["open", "linked", "timed"]
    );
    assert_eq!(events[1]["lessonSessionId"], "open");
    assert_eq!(events[1]["startsAt"], events[0]["startsAt"]);
    assert!(events[2].get("lessonSessionId").is_none());
    assert_eq!(home["highlights"]["cards"]["unread"], 0);
}

#[edaya_foundation::scenario]
fn guardian_keeps_seeing_a_started_lesson_before_its_roll_exists() {
    let mut db = school();
    enroll(&mut db);
    let lesson = |id: &str, hour: u32, offering: &str| {
        json!({"id":id,"schoolId":"eden","createdAt":"2026-09-01T00:00:00Z","classGroupId":"a","classSubjectId":offering,"displayLabel":id,"status":"pending",
            "startsAt":format!("2026-09-03T{hour:02}:00:00Z"),"endsAt":format!("2026-09-03T{:02}:00:00Z",hour+1)})
        .to_string()
    };
    for row in [
        lesson("morning", 8, "literature-a"),
        lesson("evening", 18, "literature-a"),
    ] {
        db.execute("INSERT INTO lessons(doc) VALUES(?)", [row])
            .unwrap();
    }
    choose_subject(&db, "literature-a", "e1");
    let day = |db: &Database, now: &str| {
        let home = family_read_at(
            db,
            "queries/get-guardian-home",
            json!({"studentId":"s1","academicYearId":"y1","day":"2026-09-03"}),
            "y1",
            now.parse().unwrap(),
        )
        .unwrap();
        home["events"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["id"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    for now in ["2026-09-01T08:30:00Z", "2026-09-03T12:00:00Z"] {
        assert_eq!(day(&db, now), ["morning", "evening"]);
    }
    // It opens before, during and after the lesson.
    let opened = |db: &Database, now: &str| {
        let lesson = json!({"studentId":"s1","academicYearId":"y1","occurrenceId":"morning","kind":"lesson"});
        let path = "guardian/calendar/occurrence";
        let found = family_read_at(db, path, lesson, "y1", now.parse().unwrap()).unwrap();
        found["occurrence"]["id"].clone()
    };
    for hour in ["07", "08", "12"] {
        let now = format!("2026-09-03T{hour}:30:00Z");
        assert_eq!(opened(&db, &now), "morning", "{now}");
    }
    // The room of the class is shown, unless the lesson has its own.
    let rooms = |db: &Database| {
        let days = json!({"studentId":"s1","startDate":"2026-09-03","endDate":"2026-09-03"});
        let now = "2026-09-03T12:00:00Z".parse().unwrap();
        let week = family_read_at(db, "queries/get-student-timetable", days, "y1", now).unwrap();
        [0, 1].map(|n| week["events"][n]["room"].clone())
    };
    assert_eq!(rooms(&db), [json!(null), json!(null)]);
    db.execute_batch(r#"INSERT INTO school_resources(doc) VALUES('{"id":"r1","schoolId":"eden","name":"Room 1","kind":"location"}'),('{"id":"lab","schoolId":"eden","name":"Lab","kind":"location"}'),('{"id":"kit","schoolId":"eden","name":"A kit","kind":"equipment"}');
        INSERT INTO resource_allocations(doc) VALUES('{"id":"x1","resourceId":"r1","classGroupId":"a"}'),('{"id":"x2","resourceId":"lab","lessonSessionId":"evening"}'),('{"id":"x3","resourceId":"kit","classGroupId":"a"}')"#)
        .unwrap();
    assert_eq!(rooms(&db), [json!("Room 1"), json!("Lab")]);
    // History still needs evidence that the child took part.
    assert!(day(&db, "2026-09-05T12:00:00Z").is_empty());
    // A subject that the child does not take stays out of view.
    db.execute("DELETE FROM subject_enrollments", []).unwrap();
    assert!(day(&db, "2026-09-03T12:00:00Z").is_empty());
    assert_eq!(opened(&db, "2026-09-03T08:30:00Z"), json!(null));
}

#[edaya_foundation::scenario]
fn guardian_link_edits_and_endings_cannot_be_combined() {
    let mut db = school();
    enroll(&mut db);
    let update = "commands/update-guardian-student-link";
    let edit = json!({"guardianId":"guardian-id","studentId":"s1","canPickup":true});
    let saved = post(&mut db, update, edit).unwrap();
    assert_eq!(saved["canPickup"], true);

    let end = json!({"guardianId":"guardian-id","studentId":"s1","ended":true});
    let mut mixed = end.clone();
    mixed["canPickup"] = json!(false);
    assert!(matches!(
        post(&mut db, update, mixed),
        Err(Error::Invalid(_))
    ));
    assert_eq!(post(&mut db, update, end).unwrap(), saved);
}

#[edaya_foundation::scenario]
fn ending_a_relationship_hides_one_child_and_allows_removal() {
    let mut db = school();
    enroll(&mut db);
    let unlink = "commands/update-guardian-student-link";
    let pair = |student: &str| json!({"guardianId":"guardian-id","studentId":student,"ended":true});
    assert_eq!(
        family_read(&db, unlink, pair("s1"), "y1"),
        Err(Error::Forbidden)
    );
    assert!(matches!(
        post(
            &mut db,
            "commands/remove-guardian",
            json!({"guardianId":"guardian-id"})
        ),
        Err(Error::Conflict("GUARDIAN_HAS_DEPENDENCIES", _))
    ));
    post(&mut db, unlink, pair("s1")).unwrap();
    let left = family_read(&db, "guardian/child-choices", json!({}), "y1").unwrap();
    assert_eq!(left["children"].as_array().unwrap().len(), 1);
    assert_eq!(left["children"][0]["id"], "s2");
    assert_eq!(post(&mut db, unlink, pair("s1")), Err(Error::Missing));
    post(&mut db, unlink, pair("s2")).unwrap();
    post(
        &mut db,
        "commands/remove-guardian",
        json!({"guardianId":"guardian-id"}),
    )
    .unwrap();
    assert_eq!(count_rows(&db, "guardians WHERE id='guardian-id'"), 0);
}

#[edaya_foundation::scenario]
fn guardian_home_filters_events_cards_and_periods_by_child_and_year() {
    let mut db = school();
    setup_subjects(&db);
    enroll(&mut db);
    choose_subject(&db, "math", "e1");
    db.execute_batch("INSERT INTO dashboard_dues VALUES ('fee','i','y1','s1','2026-08-30',340,'Fee'),('other','i','y1','s2',NULL,100,'Other'),('future','i','y2','s1',NULL,500,'New year');
        INSERT INTO family_papers VALUES ('doc','s1','y1'), ('otherdoc','s2','y1');
        INSERT INTO family_portraits VALUES ('photo','s1','pending','2026-08-31');
        INSERT INTO message_deliveries(doc) SELECT json_object('id',id,'subjectId',subject,'schoolId','eden','recipientKind','guardian','recipientId','guardian-id','createdAt','2026-08-31','status',state) FROM (SELECT 'a' id,'owner' subject,'sent' state UNION SELECT 'b','owner','read' UNION SELECT 'c','else','sent');
        INSERT INTO family_marks VALUES ('score','s1','y1');
        INSERT INTO family_feedback_open VALUES ('feedback','s1','a');
        UPDATE class_subjects SET doc=json_set(doc,'$.completedPercentage',51) WHERE id='art';").unwrap();
    let schedule = "queries/get-guardian-home";
    let selection =
        json!({"studentId":"s1","academicYearId":"y1","day":"2026-09-03","classGroupId":"a"});
    for (id, subject) in [("1", "math"), ("2", "music")] {
        let row = json!({"id":id,"classGroupId":"a","classSubjectId":subject,"timetableTeacherIds":["teacher-id"],
            "startsAt":"2026-09-03T08:00:00Z","endsAt":"2026-09-03T09:00:00Z","status":"pending","displayLabel":"Lesson"});
        db.execute("INSERT INTO lessons(doc) VALUES(?)", [row.to_string()])
            .unwrap();
    }
    let home = family_read(&db, schedule, selection.clone(), "y1").unwrap();
    assert_eq!(
        home["highlights"]["cards"],
        json!({"balance":340,"overdue":1,"dueDate":"2026-08-30T00:00:00.000Z",
      "absent":0,"late":0,"surveys":1,"progress":51,"documents":1,"marks":1,"reports":0,"unread":1,"photo":"pending"})
    );
    assert_eq!(home["events"].as_array().unwrap().len(), 1);
    assert_eq!(home["events"][0]["id"], "1");
    assert_eq!(home["events"][0]["teacherName"], "Jules Cole");
    let sibling =
        json!({"studentId":"s2","academicYearId":"y1","day":"2026-09-03","classGroupId":"a"});
    let second = family_read(&db, schedule, sibling, "y1").unwrap();
    assert_eq!(second["highlights"]["cards"]["balance"], 100);
    assert_eq!(second["highlights"]["cards"]["marks"], 0);
    assert_eq!(second["events"], json!([]));
    db.execute_batch(
        "INSERT INTO dashboard_reports VALUES ('report','p1','s1',1);
        UPDATE lessons SET doc=json_remove(doc,'$.endsAt') WHERE id='1';",
    )
    .unwrap();
    let partial = family_read(&db, schedule, selection.clone(), "y1").unwrap();
    assert_eq!(partial["events"], Value::Null);
    assert_eq!(partial["highlights"]["cards"]["reports"], 1);
    assert!(partial["highlights"]["cards"].get("marks").is_none());
    db.execute("DELETE FROM guardian_links WHERE student='s1'", [])
        .unwrap();
    assert_eq!(
        family_read(&db, schedule, selection, "y1"),
        Err(Error::Forbidden)
    );
}

#[edaya_foundation::scenario]
fn guardian_alerts_are_atomic_scoped_and_do_not_repeat_after_a_preference_change() {
    let mut db = school();
    enroll(&mut db);
    let mut q = submission();
    q["entries"][0]["status"] = json!("late");
    q["entries"][0]["teacherExplanation"] = json!("staff-only");
    db.execute_batch("CREATE TEMP TRIGGER fail_alert BEFORE INSERT ON notification_outbox BEGIN SELECT RAISE(ABORT,'unavailable'); END;").unwrap();
    assert_eq!(post(&mut db, SUBMIT, q.clone()), Err(Error::Storage));
    assert_counts(&db, 0);
    assert_eq!(count_rows(&db, "message_deliveries"), 0);
    db.execute_batch("DROP TRIGGER fail_alert").unwrap();
    let submitted = post(&mut db, SUBMIT, q.clone()).unwrap();
    let notice: String = db
        .query_row("SELECT doc FROM message_deliveries", [], |r| r.get(0))
        .unwrap();
    assert!(!notice.contains("staff-only"));
    let message: Value = serde_json::from_str(&notice).unwrap();
    assert_eq!(message["title"], "Ben Test — En retard");
    assert_eq!(
        message["sourceKey"],
        "attendance.recorded:s1:daily:a:2026-09-02:late"
    );
    assert_eq!(message["recipientId"], "guardian-id");
    db.execute_batch("UPDATE guardian_links SET doc=json_set(doc,'$.receivesAttendanceAlerts',json('false')) WHERE student='s1'").unwrap();
    assert_eq!(post(&mut db, SUBMIT, q.clone()).unwrap(), submitted);
    q["requestId"] = json!("new-day");
    q["occurrence"]["date"] = json!("2026-09-03");
    post(&mut db, SUBMIT, q).unwrap();
    assert_eq!(count_rows(&db, "notification_outbox"), 1);
    assert_eq!(
        count_rows(&db, "command_outbox WHERE processed_at IS NOT NULL"),
        2
    );
}
