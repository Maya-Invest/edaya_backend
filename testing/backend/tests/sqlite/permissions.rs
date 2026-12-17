use super::*;
use edaya_school::domain::people::staff;

#[edaya_foundation::scenario]
fn ended_assignments_and_inactive_teacher_block_the_same_session() {
    let mut db = school();
    enroll(&mut db);
    let ask = |path: &str, input: Value| -> Result<Value> {
        let school = SchoolId::new("eden")?;
        let repo = Store::open(FixtureSql(&db), &school)?;
        dispatch(
            &repo,
            SchoolRequest {
                policy: school_policy(),
                school,
                method: "POST".into(),
                path: if path.starts_with("internal-") {
                    path.into()
                } else {
                    format!("/core/{path}")
                },
                principal: Principal {
                    subject: SubjectId::new("t-account")?,
                    assurance: Assurance::Standard,
                    teacher_scope: None,
                },
                actor: Some(ActorId::new("teacher-id")?),
                kind: Some(Kind::Teacher),
                year: Some(YearId::new("y1")?),
                body: input,
            },
            "2026-09-01T08:30:00Z".parse().unwrap(),
        )
    };
    let roster = || {
        ask(
            "queries/get-teacher-class-roster",
            json!({"classGroupId":"a","academicYearId":"y1"}),
        )
    };
    let catalog = || {
        ask(
            "queries/get-teacher-assignment-catalog",
            json!({"academicYearId":"y1"}),
        )
    };
    assert_eq!(roster().unwrap()["students"][0]["id"], "s1");
    setup_subjects(&db);
    for (id, subject, teacher) in [
        ("own", "literature-a", "teacher-id"),
        ("other-subject", "art", "teacher-id"),
        ("other-teacher", "literature-a", "substitute"),
    ] {
        let lesson = json!({"id":id,"classGroupId":"a","classSubjectId":subject,"timetableTeacherIds":[teacher],"startsAt":"2026-09-03T08:00:00Z"});
        db.execute("INSERT INTO lessons(doc) VALUES(?)", [lesson.to_string()])
            .unwrap();
    }
    let lesson_call = |id: &str| {
        ask(
            "queries/get-attendance-call",
            json!({"occurrence":{"kind":"lesson","lessonSessionId":id}}),
        )
    };
    let lesson_records = |id: &str| {
        ask(
            "entities/attendance-records/list",
            json!({"sheetId":format!("lesson:{id}")}),
        )
    };
    // A subject teacher without homeroom access is limited to their own calls.
    db.execute(
        "UPDATE teacher_assignments SET doc=json_set(doc,'$.status','ended') WHERE id='home-a'",
        [],
    )
    .unwrap();
    assert_eq!(lesson_records("own").unwrap(), json!([]));
    assert_eq!(lesson_records("other-subject"), Err(Error::Forbidden));
    assert_eq!(lesson_records("other-teacher"), Err(Error::Forbidden));
    db.execute(
        "UPDATE teacher_assignments SET doc=json_set(doc,'$.status','active') WHERE id='home-a'",
        [],
    )
    .unwrap();
    // An active homeroom grants a class-wide read, never another teacher's call.
    assert_eq!(lesson_records("other-subject").unwrap(), json!([]));
    assert_eq!(lesson_records("other-teacher").unwrap(), json!([]));
    assert_eq!(lesson_call("own").unwrap()["submitted"], false);
    assert_eq!(lesson_call("other-subject"), Err(Error::Forbidden));
    assert_eq!(lesson_call("other-teacher"), Err(Error::Forbidden));
    db.execute("UPDATE teacher_assignments SET doc=json_set(doc,'$.endsAt','2026-09-01T08:30:00Z') WHERE id='lit-a'",[]).unwrap();
    assert_eq!(lesson_call("own"), Err(Error::Forbidden));
    assert_eq!(lesson_records("own").unwrap(), json!([]));
    let active = catalog().unwrap();
    assert_eq!(active["classes"][0]["id"], "a");
    assert_eq!(active["classSubjects"], json!([]));
    assert_eq!(active["subjects"], json!([]));
    db.execute(
        "UPDATE teacher_assignments SET doc=json_set(doc,'$.status','ended') WHERE id='home-a'",
        [],
    )
    .unwrap();
    assert_eq!(catalog().unwrap()["classes"], json!([]));
    assert_eq!(lesson_records("own"), Err(Error::Forbidden));
    assert_eq!(roster(), Err(Error::Forbidden));
    db.execute(
        "UPDATE teachers SET doc=json_set(doc,'$.isActive',json('false'))",
        [],
    )
    .unwrap();
    assert_eq!(catalog(), Err(Error::Forbidden));
}

#[edaya_foundation::scenario]
fn revoked_or_relinked_staff_cannot_reuse_the_old_membership() {
    let mut db = school();
    let grants =
        |db: &mut Database| request(db, "GET", "authorization/effective-grants", json!({}));
    let profiles =
        |db: &mut Database| request(db, "GET", "authorization/profiles", json!({})).unwrap();
    assert!(grants(&mut db).is_ok());
    db.execute(
        "UPDATE staff_members SET doc=json_set(doc,'$.isActive',json('false'))",
        [],
    )
    .unwrap();
    assert_eq!(grants(&mut db), Err(Error::Forbidden));
    assert!(
        profiles(&mut db)
            .as_array()
            .unwrap()
            .iter()
            .all(|m| m["kind"] != "staff")
    );
    db.execute("UPDATE staff_members SET doc=json_set(doc,'$.isActive',json('true'),'$.subjectId','new-account')",[]).unwrap();
    assert_eq!(grants(&mut db), Err(Error::Forbidden));
    assert_eq!(profiles(&mut db)[0]["kind"], "guardian");
}

#[edaya_foundation::scenario]
fn assignment_target_permissions_match_the_complete_pinned_catalog() {
    let catalog: Value =
        serde_json::from_str(include_str!("../../../../data/catalogs/permissions.json")).unwrap();
    for entry in catalog["items"].as_array().unwrap() {
        let action = entry["permission"].as_str().unwrap();
        for target in [
            "class_group",
            "class_subject",
            "lesson_session",
            "assessment",
        ] {
            assert_eq!(
                staff::permits(action, target),
                entry["assignmentTargets"]
                    .as_array()
                    .unwrap()
                    .contains(&json!(target)),
                "{action} on {target}"
            );
        }
    }
}

#[edaya_foundation::scenario]
fn lesson_delegation_is_limited_to_the_assigned_session_and_revoked_on_removal() {
    let mut db = school();
    db.execute("INSERT INTO lessons(doc) SELECT json_set(doc,'$.id','lesson-2') FROM lessons WHERE id='lesson-1'",[]).unwrap();
    let command = json!({"staffId":"staff-id","lessonSessionId":"lesson-1","id":"shift","academicYearId":"y1","permissions":["ATTENDANCE_RECORD"],"responsibility":"Monitor"});
    let assign = "commands/assign-staff-to-lesson-session";
    db.execute("UPDATE profiles SET doc=json_set(doc,'$.grants',json(?)) WHERE kind='staff'",[json!([
        {"permission":"ATTENDANCE_RECORD","scopes":[{"kind":"school"}],"source":"manual","endsAt":"2026-12-31T12:00:00Z"},
        {"permission":"ACCESS_CONTROL_MANAGE","scopes":[{"kind":"school"}],"source":"manual"}]).to_string()]).unwrap();
    assert_eq!(
        post(&mut db, assign, command.clone()),
        Err(Error::Forbidden)
    );
    db.execute(
        "UPDATE profiles SET doc=json_remove(doc,'$.grants[0].endsAt') WHERE kind='staff'",
        [],
    )
    .unwrap();
    post(&mut db, assign, command).unwrap();
    db.execute(
        "UPDATE profiles SET doc=json_remove(doc,'$.grants[0]') WHERE kind='staff'",
        [],
    )
    .unwrap();
    let call = |db: &mut Database, id: &str| {
        post(
            db,
            "queries/get-attendance-call",
            json!({"occurrence":{"kind":"lesson","lessonSessionId":id}}),
        )
    };
    assert_eq!(call(&mut db, "lesson-1").unwrap()["submitted"], false);
    assert_eq!(call(&mut db, "lesson-2"), Err(Error::Forbidden));
    assert_eq!(post(&mut db, SUBMIT, submission()), Err(Error::Forbidden));
    post(
        &mut db,
        "commands/remove-staff-assignment",
        json!({"staffAssignmentId":"shift"}),
    )
    .unwrap();
    assert_eq!(call(&mut db, "lesson-1"), Err(Error::Forbidden));
}

#[edaya_foundation::scenario]
fn access_changes_recheck_delegation_and_rollback_bindings_when_stamping_fails() {
    let mut db = school();
    let assign = "commands/assign-staff-permission";
    let apply = "commands/apply-staff-permission-profile";
    let manage = json!({"permission":"ACCESS_CONTROL_MANAGE","scopes":[{"kind":"school"}],"source":"manual"});
    let read = json!({"permission":"CLASS_READ","scopes":[{"kind":"grade_level","gradeLevelId":"g0"}],"source":"manual","academicYearId":"y1","endsAt":"2026-12-31T12:00:00Z"});
    db.execute(
        "UPDATE profiles SET doc=json_set(doc,'$.grants',json(?)) WHERE kind='staff'",
        [json!([manage, read]).to_string()],
    )
    .unwrap();
    let mut manual = json!({"id":"partial","schoolId":"eden","staffId":"staff-id","academicYearId":"y1","permission":"CLASS_READ","customScopes":[{"kind":"class_group","classGroupId":"a"}]});
    assert_eq!(post(&mut db, assign, manual.clone()), Err(Error::Forbidden));
    manual["endsAt"] = json!("2026-10-01T12:00:00Z");
    let mut broad = manual.clone();
    broad["customScopes"] = json!([{"kind":"all","grain":"class_group"}]);
    assert_eq!(post(&mut db, assign, broad), Err(Error::Forbidden));
    post(&mut db, assign, manual.clone()).unwrap();
    let mut moved = manual.clone();
    moved["academicYearId"] = json!("y2");
    assert!(matches!(
        post(&mut db, assign, moved),
        Err(Error::Conflict("PERMISSION_ASSIGNMENT_TARGET_LOCKED", _))
    ));
    post(
        &mut db,
        "commands/remove-staff-permission",
        json!({"assignmentId":"partial"}),
    )
    .unwrap();
    db.execute_batch("UPDATE school SET doc=json_set(doc,'$.ownerSubjectId','owner');
          CREATE TRIGGER reject_stamp BEFORE INSERT ON permission_assignments BEGIN SELECT RAISE(ABORT,'late failure'); END;").unwrap();
    let binding = json!({"profileId":"viewer","staffId":"staff-id","academicYearId":"y1","useDefaultScopes":false,"customScopes":[{"kind":"class_group","classGroupId":"a"}]});
    let profile =
        json!({"id":"viewer","schoolId":"eden","name":"Reader","permissions":["CLASS_READ"]});
    post(&mut db, "commands/configure-permission-profile", profile).unwrap();
    assert_eq!(post(&mut db, apply, binding.clone()), Err(Error::Storage));
    assert_eq!(
        post(
            &mut db,
            "entities/staff-permission-profile-bindings/list",
            json!({})
        )
        .unwrap(),
        json!([])
    );
    db.execute_batch("DROP TRIGGER reject_stamp").unwrap();
    post(&mut db, apply, binding).unwrap();
    assert_eq!(
        post(
            &mut db,
            "entities/staff-permission-assignments/count",
            json!({})
        )
        .unwrap(),
        json!({"count":1})
    );
}

#[edaya_foundation::scenario]
fn resolved_grants_change_with_status_dates_and_revocation_on_the_next_request() {
    let mut db = school();
    let mut cmd = json!({"id":"roster","schoolId":"eden","staffId":"staff-id","academicYearId":"y1","permission":"GRADE_READ","customScopes":[{"kind":"class_group","classGroupId":"a"}]});
    db.execute("UPDATE profiles SET doc=json_set(doc,'$.grants',json(?)) WHERE kind='staff'",[json!([
        {"permission":"ACCESS_CONTROL_MANAGE","scopes":[{"kind":"school"}],"source":"manual"},
        {"permission":"GRADE_READ","scopes":[{"kind":"all","grain":"grade_level"}],"source":"manual"}]).to_string()]).unwrap();
    let check = |db: &mut Database, expected: usize| {
        let grants = request(db, "GET", "authorization/effective-grants", Value::Null).unwrap();
        assert_eq!(
            grants["grants"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|g| g["academicYearId"] == "y1")
                .count(),
            expected
        )
    };
    let assign = "commands/assign-staff-permission";
    for (status, start, count) in [
        ("active", "2026-09-02", 0),
        ("inactive", "2026-09-01", 0),
        ("active", "2026-09-01", 1),
    ] {
        cmd["startsAt"] = json!(start);
        cmd["status"] = json!(status);
        post(&mut db, assign, cmd.clone()).unwrap();
        check(&mut db, count);
    }
    post(
        &mut db,
        "commands/remove-staff-permission",
        json!({"assignmentId":"roster"}),
    )
    .unwrap();
    check(&mut db, 0);
}

#[edaya_foundation::scenario]
fn elevated_access_includes_current_human_grants_only() -> Result<()> {
    let db = school();
    let store = Store::open(FixtureSql(&db), &SchoolId::new("eden")?)?;
    let needs = |t: Instant| {
        edaya_school::services::access::session::school_privileged(
            &store,
            &SubjectId::new("owner")?,
            t,
        )
    };
    let starts = "2026-10-01T00:00:00Z".parse().unwrap();
    let ends = "2026-11-01T00:00:00Z".parse().unwrap();
    db.execute_batch("UPDATE school SET doc=json_remove(doc,'$.ownerSubjectId','$.pendingOwnerStaffId');
        DELETE FROM staff_assignments;
        DELETE FROM permission_assignments;
        INSERT INTO permission_assignments(id,staff,year,permission,status,doc) VALUES('policy','staff-id','y1','ACCESS_CONTROL_MANAGE','active',
        json_object('startsAt','2026-10-01T00:00:00Z','endsAt','2026-11-01T00:00:00Z'));").unwrap();
    assert!(!needs(starts - chrono::Duration::seconds(1))?);
    assert!(needs(starts)?);
    assert!(!needs(ends)?);
    db.execute_batch("UPDATE staff_members SET doc=json_set(doc,'$.isActive',json('false'))")
        .unwrap();
    assert!(!needs(starts)?);
    Ok(())
}

#[edaya_foundation::scenario]
fn an_ordinary_request_without_current_policy_fails_closed() -> Result<()> {
    let db = school();
    let school = SchoolId::new("eden")?;
    let repo = Store::open(FixtureSql(&db), &school)?;
    let request = SchoolRequest {
        policy: None,
        school,
        method: "POST".into(),
        path: "/core/commands/enroll-student".into(),
        principal: Principal {
            subject: SubjectId::new("owner")?,
            assurance: Assurance::Verified,
            teacher_scope: None,
        },
        actor: Some(ActorId::new("staff-id")?),
        kind: Some(Kind::Staff),
        year: None,
        body: json!({"id":"e1","studentId":"s1","classGroupId":"a"}),
    };
    assert_eq!(
        dispatch(&repo, request, "2026-09-01T08:30:00Z".parse().unwrap()),
        Err(Error::Forbidden)
    );
    Ok(())
}

fn limit_grants(db: &Database, scope: Value, permissions: &[&str]) {
    let grants: Vec<_> = permissions
        .iter()
        .map(|p| json!({"permission":p,"scopes":[scope],"academicYearId":"y1","source":"manual"}))
        .collect();
    db.execute(
        "UPDATE profiles SET doc=json_set(doc,'$.grants',json(?)) WHERE actor='staff-id'",
        [json!(grants).to_string()],
    )
    .unwrap();
}

#[edaya_foundation::scenario]
fn a_scoped_grading_delegation_must_match_the_entire_target_and_is_rechecked_on_write() -> Result<()>
{
    let mut db = marks_db();
    teacher_request(
        &mut db,
        "POST",
        "commands/record-assessment-results",
        write_scores(),
    )?;
    let review = |db: &mut Database| {
        post(
            db,
            "queries/get-assessment-marks-review",
            json!({"assessmentId":"quiz"}),
        )
    };
    let results = |db: &mut Database| post(db, "entities/assessment-results/list", json!({}));
    let submit = |db: &mut Database| {
        post(
            db,
            "commands/submit-assessment-marks",
            json!({"assessmentId":"quiz","expectedRevision":1,"requestId":"sign"}),
        )
    };
    let roles = ["GRADE_READ", "GRADE_MANAGE"];
    for (scope, key) in [
        (
            json!({"kind":"assessment","assessmentId":"quiz","classGroupId":"a","classSubjectId":"literature-a"}),
            "assessmentId",
        ),
        (
            json!({"kind":"lesson_session","lessonSessionId":"lesson-1","classGroupId":"a","classSubjectId":"literature-a"}),
            "lessonSessionId",
        ),
        (
            json!({"kind":"subject","subjectId":"literature","classGroupId":"a","gradeLevelId":"g0"}),
            "subjectId",
        ),
    ] {
        limit_grants(&db, scope.clone(), &roles);
        assert_eq!(
            review(&mut db)?["allowedActions"]["submit"],
            true,
            "{scope}"
        );
        assert_eq!(results(&mut db)?[0]["studentId"], "s1");
        for field in [key, "classGroupId"] {
            let mut different = scope.clone();
            different[field] = json!("another");
            limit_grants(&db, different.clone(), &roles);
            assert_eq!(review(&mut db), Err(Error::Forbidden), "{different}");
            assert_eq!(results(&mut db)?, json!([]));
            assert_eq!(submit(&mut db), Err(Error::Forbidden));
        }
    }
    let all = json!({"kind":"all","grain":"assessment"});
    limit_grants(&db, all.clone(), &["GRADE_READ"]);
    assert_eq!(review(&mut db)?["allowedActions"]["submit"], false);
    assert_eq!(submit(&mut db), Err(Error::Forbidden));
    limit_grants(&db, all, &roles);
    submit(&mut db)?;
    assert_eq!(review(&mut db)?["assessment"]["marksStatus"], "submitted");
    Ok(())
}

#[edaya_foundation::scenario]
fn staff_lesson_list_is_limited_to_the_delegated_session_or_subject() -> Result<()> {
    let mut db = marks_db();
    db.execute_batch("INSERT INTO lessons(doc) SELECT json_set(doc,'$.id','lesson-2') FROM lessons WHERE id='lesson-1'").unwrap();
    let read = |db: &mut Database| post(db, "entities/lesson-sessions/list", json!({}));
    let permission = ["ATTENDANCE_RECORD"];
    limit_grants(
        &db,
        json!({"kind":"lesson_session","lessonSessionId":"lesson-2","classGroupId":"a","classSubjectId":"literature-a"}),
        &permission,
    );
    let single = read(&mut db)?;
    assert_eq!(single.as_array().unwrap().len(), 1);
    assert_eq!(single[0]["id"], "lesson-2");
    let subject =
        |id: &str| json!({"kind":"subject","subjectId":id,"classGroupId":"a","gradeLevelId":"g0"});
    limit_grants(&db, subject("literature"), &permission);
    assert_eq!(read(&mut db)?.as_array().unwrap().len(), 2);
    limit_grants(&db, subject("maths"), &permission);
    assert_eq!(read(&mut db)?, json!([]));
    Ok(())
}
