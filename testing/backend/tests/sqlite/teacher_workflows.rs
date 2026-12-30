use super::*;

fn record_incident(db: &mut Database, id: &str) -> Value {
    teacher_request(db,"POST","commands/record-incident",json!({"id":id,"schoolId":"eden","classGroupId":"a","lessonSessionId":"lesson-1","title":"Incident","description":"Details","date":"2026-11-10T09:15:00Z","kind":"major_infraction"})).unwrap()
}

#[edaya_foundation::scenario]
fn logbook_receipt_rolls_back_with_progress_and_replay_rechecks_subject_assignment() {
    let mut db = school();
    let grant = json!({"permission":"ACADEMIC_PROGRAM_MANAGE","source":"manual","scopes":[{"kind":"school"}]});
    db.execute(
        "UPDATE profiles SET doc=json_insert(doc,'$.grants[#]',json(?)) WHERE actor='staff-id'",
        [grant.to_string()],
    )
    .unwrap();
    post(
        &mut db,
        "commands/configure-subject-matter",
        json!({"id":"chapter","subjectId":"literature","name":"First","sequenceOrder":1}),
    )
    .unwrap();
    let key = "csm-literature-a-chapter";
    let payload = |request: &str, version: u32, items: Value| json!({"requestId":request,"expectedVersion":version,"proposal":{"workflow":"logbook","formatVersion":2,"targetId":"lesson-1","sessionNote":null,"progress":items}});
    let first = payload(
        "write",
        0,
        json!([{"matterId":key,"completed":true,"notes":" done "}]),
    );
    let command = "commands/save-teacher-logbook";
    db.execute_batch("CREATE TRIGGER fail_receipt BEFORE INSERT ON command_receipts BEGIN SELECT RAISE(ABORT,'storage failed'); END;").unwrap();
    assert_eq!(
        teacher_request(&mut db, "POST", command, first.clone()),
        Err(Error::Storage)
    );
    for table in [
        "class_subject_progress",
        "teacher_workflow_states",
        "command_receipts",
    ] {
        assert_eq!(
            db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r
                .get::<_, u32>(0))
                .unwrap(),
            0
        );
    }
    let link = |db: &mut Database| {
        request(
            db,
            "GET",
            &format!("entities/class-subject-matters/{key}"),
            json!({}),
        )
        .unwrap()
    };
    assert_eq!(link(&mut db)["status"], "not_started");
    db.execute_batch("DROP TRIGGER fail_receipt").unwrap();
    let saved = teacher_request(&mut db, "POST", command, first.clone()).unwrap();
    assert_eq!(link(&mut db)["status"], "completed");
    let omitted = payload("omit", 1, json!([{"matterId":key,"completed":false}]));
    let edited = teacher_request(&mut db, "POST", command, omitted).unwrap();
    assert_eq!(
        edited["payload"]["proposal"]["progress"][0]["notes"],
        "done"
    );
    assert_eq!(link(&mut db)["status"], "in_progress");
    let clear = payload(
        "clear",
        2,
        json!([{"matterId":key,"completed":false,"notes":null}]),
    );
    teacher_request(&mut db, "POST", command, clear).unwrap();
    let removed =
        teacher_request(&mut db, "POST", command, payload("remove", 3, json!([]))).unwrap();
    assert_eq!(
        removed["payload"]["before"]["progress"][0]["notes"],
        Value::Null
    );
    assert_eq!(link(&mut db)["status"], "not_started");
    assert_eq!(
        teacher_request(&mut db, "POST", command, first.clone()).unwrap(),
        saved
    );
    assert_eq!(link(&mut db)["status"], "not_started");
    db.execute("DELETE FROM teacher_assignments WHERE id='lit-a'", [])
        .unwrap();
    assert_eq!(
        teacher_request(&mut db, "POST", command, first),
        Err(Error::Forbidden)
    );
}

#[edaya_foundation::scenario]
fn teacher_pages_bind_teacher_offering_and_view_and_break_time_ties() {
    let mut db = school();
    for index in 0..33 {
        db.execute("INSERT INTO lessons(doc) SELECT json_set(doc,'$.id',?1,'$.sessionNote',?2) FROM lessons WHERE id='lesson-1'",[format!("repeat-{index:02}"),if index==0{"\u{feff}".to_string()}else{"done".into()}]).unwrap();
    }
    let get = |db: &mut Database, q: Value| teacher_request(db, "GET", "teacher/logbook", q);
    let mut q = json!({"classGroupId":"a","classSubjectId":"literature-a","view":"recorded"});
    let page = get(&mut db, q.clone()).unwrap();
    let rows = page["items"].as_array().unwrap();
    assert_eq!(rows.len(), 30);
    assert_eq!(rows[0]["id"], "repeat-32");
    assert_eq!(rows[29]["id"], "repeat-03");
    q["cursor"] = page["nextCursor"].clone();
    let second = get(&mut db, q.clone()).unwrap();
    assert_eq!(second["items"].as_array().unwrap().len(), 2);
    assert_eq!(second["items"][1]["id"], "repeat-01");
    assert_eq!(second["nextCursor"], Value::Null);
    q["view"] = json!("all");
    assert!(matches!(get(&mut db, q.clone()), Err(Error::Invalid(_))));
    q["view"] = json!("recorded");
    q["cursor"] = json!(
        q["cursor"]
            .as_str()
            .unwrap()
            .replace("teacher-id", "another")
    );
    assert!(matches!(get(&mut db, q), Err(Error::Invalid(_))));
}

#[edaya_foundation::scenario]
fn optional_selection_replay_keeps_roster_revision_and_draft_dependencies() {
    let mut db = school();
    enroll(&mut db);
    db.execute(
        "UPDATE classes SET doc=json_set(doc,'$.attendanceMode','session') WHERE id='a'",
        [],
    )
    .unwrap();
    let command = "commands/manage-student-subject-enrollments";
    let selection = |request: &str, version: u32, selection: Value| json!({"requestId":request,"expectedRevisions":{"literature-a":version},"operations":[{"studentClassEnrollmentId":"e1","classSubjectId":"literature-a","selection":selection}]});
    let input = selection("choose", 0, json!({"scope":"periods","periodIds":["p1"]}));
    let invalid = selection(
        "choose",
        0,
        json!({"scope":"periods","periodIds":["p1","p1"]}),
    );
    assert!(matches!(
        post(&mut db, command, invalid),
        Err(Error::Conflict("SUBJECT_ENROLLMENT_PERIOD_INVALID", _))
    ));
    let out = post(&mut db, command, input.clone()).unwrap();
    assert_eq!(out["revisions"]["literature-a"], 1);
    assert_eq!(post(&mut db, command, input).unwrap(), out);
    let occurrence = json!({"kind":"lesson","lessonSessionId":"lesson-1"});
    let draft = json!({"occurrence":occurrence,"requestId":"draft","expectedVersion":1,"entries":[{"studentId":"s1","status":"late"}]});
    let saved = post(&mut db, "commands/save-attendance-draft", draft).unwrap();
    assert_eq!(saved["version"], 2);
    let withdraw = selection("withdraw", 1, json!({"scope":"none"}));
    let withdrawn = post(&mut db, command, withdraw.clone()).unwrap();
    assert_eq!(withdrawn["revisions"]["literature-a"], 2);
    assert_eq!(post(&mut db, command, withdraw).unwrap(), withdrawn);
    let stored = post(
        &mut db,
        "entities/subject-enrollments/one",
        json!({"id":out["enrollmentIds"][0]}),
    )
    .unwrap();
    assert_eq!(stored["deletedBy"], "staff-id");
    let call = post(
        &mut db,
        "queries/get-attendance-call",
        json!({"occurrence":occurrence}),
    )
    .unwrap();
    assert_eq!(call["version"], 3);
    assert_eq!(call["entries"][0]["studentId"], "s1");
}

#[edaya_foundation::scenario]
fn reviewer_cannot_overwrite_an_intervening_justification_or_approve_own_request() {
    let mut db = school();
    enroll(&mut db);
    let grant =
        json!({"permission":"ATTENDANCE_VALIDATE","source":"manual","scopes":[{"kind":"school"}]});
    db.execute(
        "UPDATE profiles SET doc=json_insert(doc,'$.grants[#]',json(?)) WHERE actor='staff-id'",
        [grant.to_string()],
    )
    .unwrap();
    let mut submit = submission();
    submit["entries"][0]["status"] = json!("absent");
    post(&mut db, SUBMIT, submit).unwrap();
    let mark = post(
        &mut db,
        "entities/attendance-records/one",
        json!({"studentId":"s1"}),
    )
    .unwrap();
    let request = json!({"requestId":"appeal","expectedVersion":1,"reason":"Check register","proposal":{"workflow":"attendance","targetId":mark["id"],"status":"present","teacherExplanation":null,"notes":null}});
    let submit_correction = "commands/request-teacher-correction";
    let approve = "commands/approve-teacher-correction";
    let row = teacher_request(&mut db, "POST", submit_correction, request.clone()).unwrap();
    let mut decision = json!({"correctionId":row["id"],"requestId":"approve","expectedVersion":0,"confirmConsequences":true});
    post(&mut db,"commands/review-attendance-justification",json!({"studentId":"s1","attendanceId":"daily:a:2026-09-02","decision":"excused","reason":"illness"})).unwrap();
    assert!(matches!(
        post(&mut db, approve, decision.clone()),
        Err(Error::Conflict("CORRECTION_SOURCE_CHANGED", _))
    ));
    let official = post(
        &mut db,
        "entities/attendance-records/one",
        json!({"id":mark["id"]}),
    )
    .unwrap();
    assert_eq!(official["status"], "absent");
    assert_eq!(official["justificationStatus"], "excused");
    post(&mut db,"commands/reject-teacher-correction",json!({"correctionId":row["id"],"requestId":"reject","expectedVersion":0,"reason":"Superseded"})).unwrap();
    let own = post(&mut db, submit_correction, request).unwrap();
    decision["correctionId"] = own["id"].clone();
    assert_eq!(post(&mut db, approve, decision), Err(Error::Forbidden));
}

#[edaya_foundation::scenario]
fn approval_and_outbox_commit_together_and_replay_requires_current_permission() {
    let mut db = school();
    enroll(&mut db);
    let grants: String = db
        .query_row(
            "SELECT doc FROM profiles WHERE actor='staff-id'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let grant =
        json!({"permission":"ATTENDANCE_VALIDATE","source":"manual","scopes":[{"kind":"school"}]});
    db.execute(
        "UPDATE profiles SET doc=json_insert(doc,'$.grants[#]',json(?)) WHERE actor='staff-id'",
        [grant.to_string()],
    )
    .unwrap();
    post(&mut db, SUBMIT, submission()).unwrap();
    let mark = post(
        &mut db,
        "entities/attendance-records/one",
        json!({"studentId":"s1"}),
    )
    .unwrap();
    let request = json!({"requestId":"change","expectedVersion":1,"reason":"Update","proposal":{"workflow":"attendance","targetId":mark["id"],"status":"late","teacherExplanation":"private","notes":null}});
    let row = teacher_request(
        &mut db,
        "POST",
        "commands/request-teacher-correction",
        request,
    )
    .unwrap();
    let decide = json!({"correctionId":row["id"],"requestId":"accept","expectedVersion":0});
    let approve = "commands/approve-teacher-correction";
    db.execute_batch("CREATE TRIGGER fail_outbox BEFORE INSERT ON command_outbox WHEN NEW.event='attendance.corrected' BEGIN SELECT RAISE(ABORT,'outbox failed'); END;").unwrap();
    assert_eq!(post(&mut db, approve, decide.clone()), Err(Error::Storage));
    let state = || "SELECT count(*) FROM mark_history";
    assert_eq!(
        db.query_row(state(), [], |r| r.get::<_, u32>(0)).unwrap(),
        1
    );
    let after = post(
        &mut db,
        "entities/attendance-records/one",
        json!({"id":mark["id"]}),
    )
    .unwrap();
    assert_eq!(after, mark);
    db.execute_batch("DROP TRIGGER fail_outbox").unwrap();
    let approved = post(&mut db, approve, decide.clone()).unwrap();
    assert_eq!(approved["status"], "approved");
    assert_eq!(post(&mut db, approve, decide.clone()).unwrap(), approved);
    assert_eq!(
        db.query_row(state(), [], |r| r.get::<_, u32>(0)).unwrap(),
        2
    );
    db.execute("UPDATE profiles SET doc=? WHERE actor='staff-id'", [grants])
        .unwrap();
    assert_eq!(post(&mut db, approve, decide), Err(Error::Forbidden));
}

#[edaya_foundation::scenario]
fn incident_entity_lookup_matches_collection_scope_and_keeps_authored_review_private() {
    let mut db = curriculum_school();
    copy_class(&db, "parallel", "Other section");
    for (id, class) in [
        ("case", Some("a")),
        ("hidden", Some("parallel")),
        ("unassigned", None),
    ] {
        post(&mut db, "commands/record-incident", json!({
            "id":id,"schoolId":"eden","classGroupId":class,"title":"Incident","description":"Details",
            "date":"2026-11-10T09:15:00Z","kind":"major_infraction"
        })).unwrap();
    }

    let list = "entities/incidents/list";
    let global = post(&mut db, list, json!({})).unwrap();
    assert_eq!(global.as_array().unwrap().len(), 3);
    for row in global.as_array().unwrap() {
        let path = format!("entities/incidents/{}", row["id"].as_str().unwrap());
        assert_eq!(&request(&mut db, "GET", &path, json!({})).unwrap(), row);
    }

    db.execute_batch(
        r#"UPDATE school SET doc=json_remove(doc,'$.ownerSubjectId');
        UPDATE profiles SET doc=json_set(doc,'$.grants',json('[{
            "permission":"DISCIPLINE_READ","source":"manual","academicYearId":"y1",
            "scopes":[{"kind":"class_group","classGroupId":"a"}]
        }]')) WHERE kind='staff';"#,
    )
    .unwrap();
    for call in [request, teacher_request] {
        let rows = call(&mut db, "POST", list, json!({})).unwrap();
        assert_eq!(rows.as_array().unwrap().len(), 1);
        assert_eq!(rows[0]["id"], "case");
        assert_eq!(rows[0]["reporterId"], "staff-id");
        assert_eq!(
            call(&mut db, "GET", "entities/incidents/c%61se", json!({})).unwrap(),
            rows[0]
        );
        for id in ["hidden", "unassigned", "absent", "case%20", "case/extra"] {
            assert_eq!(
                call(
                    &mut db,
                    "GET",
                    &format!("entities/incidents/{id}"),
                    json!({})
                ),
                Err(Error::Missing)
            );
        }
        assert_eq!(
            call(&mut db, "GET", "entities/incidents/%FF", json!({})),
            Err(Error::Invalid("Invalid entity query"))
        );
    }
    assert_eq!(
        teacher_request(
            &mut db,
            "GET",
            "teacher/incidents/detail",
            json!({"classGroupId":"a","incidentId":"case"})
        ),
        Err(Error::Forbidden)
    );
    assert_eq!(
        teacher_request(
            &mut db,
            "POST",
            "queries/get-teacher-workflow-state",
            json!({"proposal":{"workflow":"discipline","targetId":"case","title":"Incident",
              "description":"Details","kind":"major_infraction","studentIds":[]}})
        ),
        Err(Error::Forbidden)
    );

    db.execute_batch(
        "UPDATE profiles SET doc=json_set(doc,'$.grants',json('[]')) WHERE kind='staff';",
    )
    .unwrap();
    for id in ["case", "absent", "%FF"] {
        assert_eq!(
            request(
                &mut db,
                "GET",
                &format!("entities/incidents/{id}"),
                json!({})
            ),
            Err(Error::Forbidden)
        );
    }
}

#[edaya_foundation::scenario]
fn incident_cursor_scopes_the_author_and_class_and_breaks_date_ties() {
    let mut db = school();
    for i in 0..31 {
        record_incident(&mut db, &format!("case-{i:02}"));
    }
    db.execute("INSERT INTO incidents(doc) SELECT json_set(doc,'$.id','case-99','$.reporterId','staff-id') FROM incidents WHERE id='case-00'",[]).unwrap();
    let get = |db: &mut Database, q: Value| teacher_request(db, "GET", "teacher/incidents", q);
    let mut q = json!({"classGroupId":"a"});
    let page = get(&mut db, q.clone()).unwrap();
    assert_eq!(page["items"][0]["id"], "case-30");
    assert_eq!(page["items"][29]["id"], "case-01");
    q["cursor"] = page["nextCursor"].clone();
    let last = get(&mut db, q.clone()).unwrap();
    assert_eq!(last["items"].as_array().unwrap().len(), 1);
    assert_eq!(last["items"][0]["id"], "case-00");
    assert_eq!(last["nextCursor"], Value::Null);
    q["classGroupId"] = json!("b");
    assert!(matches!(get(&mut db, q), Err(Error::Invalid(_))));
    assert_eq!(
        teacher_request(
            &mut db,
            "GET",
            "teacher/incidents/detail",
            json!({"classGroupId":"a","incidentId":"case-99"})
        ),
        Err(Error::Forbidden)
    );
}

#[edaya_foundation::scenario]
fn incident_action_and_resolution_rollback_together_and_revocation_blocks_replays() {
    let mut db = school();
    enroll(&mut db);
    for permission in [
        "DISCIPLINE_CREATE",
        "DISCIPLINE_READ",
        "DISCIPLINE_VALIDATE",
    ] {
        let grant = json!({"permission":permission,"source":"manual","scopes":[{"kind":"school"}]});
        db.execute(
            "UPDATE profiles SET doc=json_insert(doc,'$.grants[#]',json(?)) WHERE actor='staff-id'",
            [grant.to_string()],
        )
        .unwrap();
    }
    record_incident(&mut db, "case");
    let follow = json!({"incidentId":"case","text":"Note","requestId":"follow"});
    let path = "commands/append-incident-follow-up";
    let prior = teacher_request(&mut db, "POST", path, follow.clone()).unwrap();
    assert_eq!(prior["version"], 0);
    post(
        &mut db,
        "commands/configure-disciplinary-action",
        json!({"name":"Warning","id":"warning"}),
    )
    .unwrap();
    let cmd = json!({"incidentId":"case","involvedStudents":[{"id":"participant","studentId":"s1","role":"subject"}],"sanctions":[{"id":"action","studentId":"s1","disciplinaryActionId":"warning"}]});
    db.execute_batch("CREATE TRIGGER fail_resolve BEFORE UPDATE ON incidents WHEN NEW.doc->>'$.status'='resolved' BEGIN SELECT RAISE(ABORT,'resolution failed'); END;").unwrap();
    let resolve = "commands/resolve-incident-with-outcomes";
    assert_eq!(post(&mut db, resolve, cmd.clone()), Err(Error::Storage));
    for table in [
        "incident_participants",
        "applied_discipline",
        "dashboard_discipline",
    ] {
        assert_eq!(
            db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r
                .get::<_, u32>(0))
                .unwrap(),
            0
        );
    }
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM command_outbox WHERE event='incident.recorded'",
            [],
            |r| r.get::<_, u32>(0)
        )
        .unwrap(),
        0
    );
    assert_eq!(
        db.query_row(
            "SELECT open FROM dashboard_incidents WHERE id='case'",
            [],
            |r| r.get::<_, u32>(0)
        )
        .unwrap(),
        1
    );
    db.execute_batch("DROP TRIGGER fail_resolve").unwrap();
    post(&mut db, resolve, cmd).unwrap();
    let detail = teacher_request(
        &mut db,
        "GET",
        "teacher/incidents/detail",
        json!({"classGroupId":"a","incidentId":"case"}),
    )
    .unwrap();
    assert_eq!(detail["eligibility"]["version"], 2);
    assert_eq!(
        detail["eligibility"]["history"].as_array().unwrap().len(),
        3
    );
    assert_eq!(
        teacher_request(&mut db, "POST", path, follow.clone()).unwrap(),
        prior
    );
    db.execute("DELETE FROM teacher_assignments", []).unwrap();
    assert_eq!(
        teacher_request(&mut db, "POST", path, follow),
        Err(Error::Forbidden)
    );
}

#[edaya_foundation::scenario]
fn staff_takeover_locks_teacher_edits_after_reconciling_participants_and_preserves_receipts() {
    let mut db = curriculum_school();
    record_incident(&mut db, "case");
    let command = "commands/edit-teacher-incident";
    let edit = |request: &str, version: u32, students: Value| json!({"requestId":request,"expectedVersion":version,"proposal":{"workflow":"discipline","targetId":"case","title":"Classroom","description":"Updated details","kind":"major_infraction","studentIds":students}});
    assert_eq!(
        teacher_request(&mut db, "POST", command, edit("one", 0, json!(["s2"]))),
        Err(Error::Forbidden)
    );
    let first = edit("one", 0, json!(["s1"]));
    let stored = teacher_request(&mut db, "POST", command, first.clone()).unwrap();
    assert_eq!(stored["version"], 1);
    assert_eq!(count_rows(&db, "incident_participants"), 1);
    assert!(matches!(
        teacher_request(&mut db, "POST", command, edit("stale", 0, json!([]))),
        Err(Error::Conflict("CORRECTION_SOURCE_CHANGED", _))
    ));
    assert_eq!(count_rows(&db, "incident_participants"), 1);
    teacher_request(&mut db, "POST", command, edit("remove", 1, json!([]))).unwrap();
    assert_eq!(count_rows(&db, "incident_participants"), 0);
    let take = json!({"requestId":"take","incidentId":"case"});
    let path = "commands/take-over-teacher-incident";
    let locked = post(&mut db, path, take.clone()).unwrap();
    assert_eq!(locked["locked"], true);
    assert_eq!(post(&mut db, path, take).unwrap(), locked);
    assert!(matches!(
        teacher_request(&mut db, "POST", command, edit("late", 2, json!(["s1"]))),
        Err(Error::Conflict("CORRECTION_REQUIRED", _))
    ));
    assert_eq!(
        teacher_request(&mut db, "POST", command, first).unwrap(),
        stored
    );
    assert_eq!(count_rows(&db, "incident_participants"), 0);
}
#[edaya_foundation::scenario]
fn involvement_protects_the_incident_and_rejects_a_student_from_outside_the_class() {
    let mut db = curriculum_school();
    record_incident(&mut db, "case");
    let edited=post(&mut db,"commands/update-incident",json!({"incidentId":"case","title":"Clarified","description":"Corrected","kind":"major_infraction"})).unwrap();
    assert_eq!(edited["title"], "Clarified");
    let path = "commands/add-student-involvement";
    let add = |id: &str, student: &str| json!({"id":id,"studentId":student,"incidentId":"case","role":"subject"});
    assert!(matches!(
        post(&mut db, path, add("who", "s2")),
        Err(Error::Conflict("ACTIVE_ENROLLMENT_REQUIRED", _))
    ));
    let row = post(&mut db, path, add("who", "s1")).unwrap();
    assert_eq!(row["studentId"], "s1");
    assert!(matches!(
        post(&mut db, path, add("duplicate", "s1")),
        Err(Error::Conflict("STUDENT_ALREADY_LINKED_TO_INCIDENT", _))
    ));
    assert!(matches!(
        post(
            &mut db,
            "commands/remove-incident",
            json!({"incidentId":"case"})
        ),
        Err(Error::Conflict("INCIDENT_HAS_DEPENDENCIES", _))
    ));
    assert_eq!(count_rows(&db, "incident_participants"), 1);
}
