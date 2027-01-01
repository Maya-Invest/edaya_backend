use super::*;

#[edaya_foundation::scenario]
fn directory_and_entity_paths_do_not_fall_back_to_other_collections() {
    let mut db = school();
    for (method, path) in [
        ("GET", "directory/other/students"),
        ("POST", "directory/students"),
        ("GET", "entities/students/"),
        ("GET", "entities/students/s1/profile"),
        ("POST", "entities/unknown/list"),
        ("POST", "entities/guardian-links/list/extra"),
    ] {
        assert_eq!(
            request(&mut db, method, path, json!({})),
            Err(Error::Missing),
            "{method} {path}"
        );
    }
    for path in [
        "entities/attendance-sheets/one",
        "entities/attendance-records/count",
    ] {
        assert_eq!(family_read(&db, path, json!({}), "y1"), Err(Error::Missing));
    }
    let row = request(&mut db, "GET", "entities/students/%731", json!({})).unwrap();
    assert_eq!(row["id"], "s1");
}

#[edaya_foundation::scenario]
fn record_queries_scope_before_filter_sort_and_page() {
    let db = school();
    let read = |action: &str, q| family_read(&db, &format!("entities/students/{action}"), q, "y1");
    let query = json!({"$or":[{"firstName":"Unrelated"},{"id":{"$in":["s1","s2"]}}],
        "$orderBy":[{"field":"firstName","direction":"asc"}],"$offset":1,"$limit":1});
    assert_eq!(read("list", query.clone()).unwrap()[0]["id"], "s1");
    assert_eq!(read("count", query).unwrap(), json!({"count":2}));
    assert_eq!(read("one", json!({"id":"s3"})), Err(Error::Missing));
    assert_eq!(
        read("list", json!({"firstName":"O'Brien"})).unwrap(),
        json!([])
    );
    assert!(matches!(
        read("list", json!({"unknown":true})),
        Err(Error::Invalid(_))
    ));
    assert_eq!(
        read("list", json!({"$not":{"id":{"$in":["s1","s2"]}}})).unwrap(),
        json!([])
    );
    db.execute("DELETE FROM guardian_links WHERE student='s1'", [])
        .unwrap();
    assert_eq!(
        read("count", json!({"id":"s1"})).unwrap(),
        json!({"count":0})
    );
}

#[edaya_foundation::scenario]
fn rejects_wrong_database_and_wrong_year() {
    let mut db = school();
    enroll(&mut db);
    assert!(matches!(
        Store::open(FixtureSql(&db), &SchoolId::new("other").unwrap()),
        Err(Error::Forbidden)
    ));
    let raw: String = db
        .query_row("SELECT doc FROM profiles WHERE kind='staff'", [], |r| {
            r.get(0)
        })
        .unwrap();
    let mut profile: Profile = serde_json::from_str(&raw).unwrap();
    profile
        .grants
        .iter_mut()
        .find(|g| g.permission == "ENROLLMENT_MANAGE")
        .unwrap()
        .academic_year_id = Some(YearId::new("y2").unwrap());
    db.execute(
        "UPDATE profiles SET doc=? WHERE kind='staff'",
        [serde_json::to_string(&profile).unwrap()],
    )
    .unwrap();
    let promotion = json!({"enrollmentId":"e1","nextEnrollmentId":"e2","nextClassGroupId":"b","effectiveAt":"2027-09-01T00:00:00Z"});
    assert_eq!(
        post(&mut db, "commands/promote-student", promotion),
        Err(Error::Forbidden)
    );
}

#[edaya_foundation::scenario]
fn school_overview_scopes_each_source_and_observes_active_enrollment() {
    let mut db = school();
    enroll(&mut db);
    db.execute_batch("
        INSERT INTO dashboard_grading VALUES('exam','p1','a','s1',0);
        INSERT INTO dashboard_reports VALUES('report','p1','s1',1);
        INSERT INTO dashboard_incidents VALUES('case','a','2026-12-10',1,1),('old','a','2025-12-10',1,1);
        INSERT INTO dashboard_discipline VALUES('suspension','case','2026-12-12',NULL);
        INSERT INTO dashboard_dues VALUES('fees','one','y1','s1','2026-12-10',100,'Lunch'),
            ('fees','two','y1','s1','2026-12-11',200,'Lunch'),
            ('fees','three','y1','s1','2026-12-26',400,'Lunch');
        INSERT INTO dashboard_receipts VALUES('paid','y1','2026-12-21',99),('old','y1','2026-12-18',90),
            ('other-year','y2','2026-12-25T17:00:00Z',500);
        INSERT INTO dashboard_events VALUES('event','y1',NULL,'2026-12-25','Day off','holiday'),
            ('test','y1','p1','2026-12-27','Math','exam'),
            ('late','y1',NULL,'2027-01-01','Next week','holiday');
    ").unwrap();
    let request = json!({"schoolId":"eden","academicYearId":"y1","academicPeriodId":"p1","referenceDate":"2026-12-25"});
    let dashboard =
        |db: &mut Database| post(db, "queries/get-school-overview", request.clone()).unwrap();
    db.execute("UPDATE profiles SET doc=json_remove(doc,(SELECT fullkey FROM json_each(profiles.doc,'$.grants') WHERE value->>'$.permission'='TIMETABLE_READ')) WHERE kind='staff'",[]).unwrap();
    let restricted = dashboard(&mut db);
    assert_eq!(restricted["kpis"]["studentCount"], 1);
    let hidden = &restricted["areaHealth"]["finance"];
    assert_eq!(hidden["recentPaymentCount"], 0);
    assert_eq!(hidden["recentPaymentAmount"], 0);
    for field in [
        "overdueFeeCount",
        "publishedReportCardCount",
        "openIncidentCount",
        "incompleteGradingClassCount",
    ] {
        assert_eq!(restricted["kpis"][field], 0);
    }
    assert_eq!(restricted["upcoming"].as_array().unwrap().len(), 1);
    let append_staff_grant = |db: &mut Database, grant: Value| {
        db.execute(
            "UPDATE profiles SET doc=json_insert(doc,'$.grants[#]',json(?)) WHERE kind='staff'",
            [grant.to_string()],
        )
        .unwrap();
    };
    for (year, scope) in [
        ("y1", json!({"kind":"class_group","classGroupId":"a"})),
        ("y2", json!({"kind":"school"})),
    ] {
        append_staff_grant(
            &mut db,
            json!({"permission":"PAYMENT_READ","source":"manual","academicYearId":year,"scopes":[scope]}),
        );
    }
    assert_eq!(dashboard(&mut db)["areaHealth"]["finance"], *hidden);
    for key in [
        "REPORT_CARD_READ",
        "PAYMENT_READ",
        "DISCIPLINE_READ",
        "TIMETABLE_READ",
        "ASSESSMENT_READ",
        "GRADE_READ",
    ] {
        append_staff_grant(
            &mut db,
            json!({"permission":key,"source":"manual","scopes":[{"kind":"school"}]}),
        );
    }
    let full = dashboard(&mut db);
    let mut foreign = request.clone();
    foreign["schoolId"] = json!("other");
    assert_eq!(
        post(&mut db, "queries/get-school-overview", foreign),
        Err(Error::Forbidden)
    );
    assert_eq!(
        full["areaHealth"]["finance"],
        json!({"overdueAmount":300,"studentsWithBalance":1,"recentPaymentAmount":99,"recentPaymentCount":1})
    );
    assert_eq!(
        full["areaHealth"]["schoolLife"]["unresolvedDisciplineCount"],
        1
    );
    assert_eq!(
        full["areaHealth"]["academics"]["gradingCompletionPercent"],
        0.0
    );
    assert_eq!(full["kpis"]["publishedReportCardCount"], 1);
    assert_eq!(full["kpis"]["unpublishedReportCardCount"], 0);
    assert_eq!(full["classRiskRows"][0]["riskLevel"], "needs_action");
    assert_eq!(
        full["actionItems"],
        json!([{"key":"overdue_fees","count":1,"amount":300},{"key":"high_severity_incidents","count":1},{"key":"incomplete_grading","count":1}])
    );
    assert_eq!(full["upcoming"].as_array().unwrap().len(), 4);
    assert_eq!(full["upcoming"][0]["highlight"], true);
    assert_eq!(full["upcoming"][3]["id"], "period-end-p1");
}

#[edaya_foundation::scenario]
fn french_sort_order_survives_edits_page_boundaries_and_roster_cursors() {
    let mut db = school();
    db.execute(
        "UPDATE classes SET doc=json_set(doc,'$.capacity',40) WHERE id='a'",
        [],
    )
    .unwrap();
    for n in 0..31 {
        let name = match n {
            28 => "Elodie",
            29 => "Élodie",
            30 => "Zola",
            _ => "Ana",
        };
        let student = format!("pupil-{n:02}");
        post(&mut db, "commands/register-student", json!({
            "schoolId":"eden","id":student,"firstName":name,"lastName":"Traoré","requestId":student
        })).unwrap();
        post(
            &mut db,
            "commands/enroll-student",
            json!({
                "studentId":student,"classGroupId":"a","id":format!("seat-{n}")
            }),
        )
        .unwrap();
    }
    let ordered = |db: &mut Database| {
        let page = request(
            db,
            "GET",
            "directory/students",
            json!({
                "classGroupId":"a","sort":"name","offset":28,"limit":3
            }),
        )
        .unwrap();
        page["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["firstName"].clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(ordered(&mut db), ["Elodie", "Élodie", "Zola"]);
    let mut q = json!({"classGroupId":"a","periodId":"p1"});
    let first = request(&mut db, "GET", "reports/class-roster", q.clone()).unwrap();
    assert_eq!(first["items"][29]["studentId"], "pupil-29");
    assert!(first["nextCursor"].is_string());
    q["cursor"] = first["nextCursor"].clone();
    let last = request(&mut db, "GET", "reports/class-roster", q).unwrap();
    assert_eq!(last["items"].as_array().unwrap().len(), 1);
    assert_eq!(last["items"][0]["studentId"], "pupil-30");
    assert_eq!(last["nextCursor"], Value::Null);
    post(
        &mut db,
        "commands/update-student-profile",
        json!({"studentId":"pupil-30","firstName":"Çafer"}),
    )
    .unwrap();
    assert_eq!(ordered(&mut db), ["Çafer", "Elodie", "Élodie"]);
}

#[edaya_foundation::scenario]
fn student_directory_scopes_relations_and_exports_and_uses_weighted_grades() {
    let mut db = school();
    enroll(&mut db);
    db.execute_batch(
        "
      INSERT INTO dashboard_grading VALUES('exam','p1','a','s1',1),('quiz','p1','a','s1',1);
      INSERT INTO grade_scores VALUES('exam','s1',80,100,3),('quiz','s1',6,10,1);
      INSERT INTO dashboard_photo_queue VALUES('s1'),('s2');",
    )
    .unwrap();
    let page = |db: &mut Database, input: Value| request(db, "GET", "directory/students", input);
    let roster = |db: &mut Database| {
        request(
            db,
            "GET",
            "directory/class-roster/member-ids",
            json!({"classGroupId":"a"}),
        )
    };
    assert_eq!(
        page(&mut db, json!({"photoReview":"pending"})).unwrap()["total"],
        2
    );
    assert!(matches!(
        page(&mut db, json!({"sort":"average"})),
        Err(Error::Forbidden)
    ));
    let scoped = |db: &mut Database, s: &str| {
        let grants = json!([{"permission":"STUDENT_READ","source":"manual","scopes":[{"kind":"student","studentId":s}]},
            {"permission":"GRADE_READ","source":"manual","scopes":[{"kind":"student","studentId":s}]}]);
        db.execute(
            "UPDATE profiles SET doc=json_set(doc,'$.grants',json(?)) WHERE kind='staff'",
            [grants.to_string()],
        )
        .unwrap();
    };
    scoped(&mut db, "s1");
    let result = page(
        &mut db,
        json!({"sort":"average","periodId":"p1","photoReview":"pending"}),
    )
    .unwrap();
    assert_eq!(result["total"], 1);
    assert_eq!(result["rows"][0]["average"], 15.0);
    assert_eq!(result["rows"][0]["guardianName"], Value::Null);
    assert_eq!(roster(&mut db).unwrap(), json!({"studentIds":["s1"]}));
    assert!(matches!(
        page(&mut db, json!({"sort":"attendance"})),
        Err(Error::Forbidden)
    ));
    assert!(matches!(
        page(&mut db, json!({"view":"class-roster"})),
        Err(Error::Invalid(_))
    ));
    scoped(&mut db, "s2");
    assert_eq!(roster(&mut db).unwrap(), json!({"studentIds":[]}));
    assert_eq!(page(&mut db, json!({"q":"Ben"})).unwrap()["total"], 0);
}

#[edaya_foundation::scenario]
fn enrollment_visibility_honors_year_grants_even_without_a_selected_year() {
    let mut db = school();
    enroll(&mut db);
    post(&mut db,"commands/promote-student",json!({"enrollmentId":"e1","nextEnrollmentId":"e2","nextClassGroupId":"b","effectiveAt":"2027-09-01T00:00:00Z"})).unwrap();
    for (year, id) in [("y1", "e1"), ("y2", "e2")] {
        let grants = json!([{"permission":"ENROLLMENT_READ","source":"manual","academicYearId":year,"scopes":[{"kind":"school"}]}]);
        db.execute(
            "UPDATE profiles SET doc=json_set(doc,'$.grants',json(?)) WHERE kind='staff'",
            [grants.to_string()],
        )
        .unwrap();
        let list = post(&mut db, "entities/enrollments/list", json!({})).unwrap();
        assert_eq!(list.as_array().unwrap().len(), 1);
        assert_eq!(list[0]["id"], id);
        assert_eq!(
            post(&mut db, "entities/enrollments/count", json!({})).unwrap(),
            json!({"count":1})
        );
    }
}

#[edaya_foundation::scenario]
fn guardian_directory_never_uses_student_details_without_a_student_grant() {
    let mut db = school();
    enroll(&mut db);
    let list = |db: &mut Database, q| request(db, "GET", "directory/guardians", q);
    let all = list(&mut db, json!({"q":"alex","sort":"students"})).unwrap();
    assert_eq!(all["studentsRaw"].as_array().unwrap().len(), 2);
    assert_eq!(all["enrollmentsRaw"][0]["id"], "e1");
    let grants =
        json!([{"permission":"PARENT_READ","source":"manual","scopes":[{"kind":"school"}]}]);
    db.execute(
        "UPDATE profiles SET doc=json_set(doc,'$.grants',json(?)) WHERE kind='staff'",
        [grants.to_string()],
    )
    .unwrap();
    let redacted = list(&mut db, json!({"q":"ALEX","sort":"relation"})).unwrap();
    assert_eq!(redacted["total"], 1);
    assert_eq!(redacted["guardiansRaw"], all["guardiansRaw"]);
    assert_eq!(redacted["linksRaw"], all["linksRaw"]);
    assert_eq!(redacted["studentsRaw"], json!([]));
    assert_eq!(redacted["enrollmentsRaw"], json!([]));
    assert_eq!(
        list(&mut db, json!({"sort":"students"})),
        Err(Error::Forbidden)
    );
}

#[edaya_foundation::scenario]
fn year_scoped_directory_suppresses_placements_and_marks_from_other_years() {
    let mut db = school();
    enroll(&mut db);
    post(&mut db, SUBMIT, submission()).unwrap();
    post(&mut db,"commands/promote-student",json!({"enrollmentId":"e1","nextEnrollmentId":"e2","nextClassGroupId":"b","effectiveAt":"2027-09-01T00:00:00Z"})).unwrap();
    let mut future = submission();
    future["requestId"] = json!("second-year");
    future["occurrence"] = json!({"kind":"daily","classGroupId":"b","date":"2027-09-04"});
    future["entries"][0]["status"] = json!("absent");
    post(&mut db, SUBMIT, future).unwrap();
    let grants:Vec<_>=["ATTENDANCE_READ","STUDENT_READ","ENROLLMENT_READ","CLASS_READ"].into_iter().map(|key|json!({"permission":key,"source":"manual","academicYearId":"y1","scopes":[{"kind":"school"}]})).collect();
    db.execute(
        "UPDATE profiles SET doc=json_set(doc,'$.grants',json(?)) WHERE kind='staff'",
        [json!(grants).to_string()],
    )
    .unwrap();
    let row = request(&mut db, "GET", "directory/students", json!({"q":"Ben"})).unwrap();
    assert_eq!(row["rows"][0]["classId"], Value::Null);
    assert_eq!(row["rows"][0]["enrollmentId"], Value::Null);
    assert_eq!(row["rows"][0]["attendance"], 100.0);
    let filtered = json!({"classGroupId":"b"});
    assert_eq!(
        request(&mut db, "GET", "directory/students", filtered.clone()).unwrap()["total"],
        0
    );
    assert_eq!(
        request(
            &mut db,
            "GET",
            "directory/class-roster/member-ids",
            filtered
        )
        .unwrap(),
        json!({"studentIds":[]})
    );
}

#[edaya_foundation::scenario]
fn people_are_found_without_accents_in_either_name_order() {
    let mut db = curriculum_school();
    db.execute_batch("UPDATE classes SET doc=json_set(doc,'$.capacity',30)")
        .unwrap();
    for (id, first, last) in [
        ("p1", "Zoé", "Abélard"),
        ("p2", "Anaïs", "Œuvrard"),
        ("p3", "Bruno", "Zadi"),
        ("p4", "Ama", "Tchéouina"),
        ("p5", "Ama", "Tchéouéli"),
    ] {
        post(&mut db, "commands/register-student", json!({"schoolId":"eden","id":id,"firstName":first,"lastName":last,"requestId":id,"identifier":format!("LY-{id}")})).unwrap();
        post(
            &mut db,
            "commands/enroll-student",
            json!({"studentId":id,"classGroupId":"a","id":format!("seat-{id}")}),
        )
        .unwrap();
        post(&mut db, "commands/register-teacher", json!({"schoolId":"eden","id":format!("t-{id}"),"requestId":format!("t-{id}"),"firstName":first,"lastName":last,"sendAccountInvitation":false,"isActive":true})).unwrap();
        post(&mut db, "commands/register-guardian", json!({"schoolId":"eden","id":format!("g-{id}"),"requestId":format!("g-{id}"),"firstName":first,"lastName":last,"sendAccountInvitation":false})).unwrap();
    }
    for (path, key, prefix) in [
        ("directory/students", "rows", ""),
        ("directory/teachers", "teachers", "t-"),
        ("directory/guardians", "guardiansRaw", "g-"),
    ] {
        for (text, id) in [
            ("abelard zoe", "p1"),
            ("ZOÉ Abélard", "p1"),
            ("oeuvr anais", "p2"),
            ("zadi", "p3"),
        ] {
            let page = request(&mut db, "GET", path, json!({"q":text})).unwrap();
            assert_eq!(page["total"], 1, "{path} {text}");
            assert_eq!(page[key][0]["id"], format!("{prefix}{id}"));
        }
        let none = request(&mut db, "GET", path, json!({"q":"zoe zadi"})).unwrap();
        assert_eq!(none["total"], 0, "{path}");
    }
    let code = request(&mut db, "GET", "directory/students", json!({"q":"LY p1"})).unwrap();
    assert_eq!(code["rows"][0]["id"], "p1");
    // A class list follows family names, with accents where French puts them.
    let class = request(
        &mut db,
        "GET",
        "directory/students",
        json!({"classGroupId":"a"}),
    )
    .unwrap();
    let order: Vec<_> = class["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|r| r["id"].as_str().filter(|id| id.starts_with('p')))
        .collect();
    assert_eq!(order, ["p1", "p2", "p5", "p4", "p3"]);
}

#[edaya_foundation::scenario]
fn identifier_changes_refresh_search_keys_and_do_not_reapply_on_replay() {
    let mut db = school();
    let cmd = "commands/correct-human-identifier";
    let mut q = json!({"entityId":"s1","group":"students","expectedIdentifier":null,"identifier":" ab-123 ","requestId":"first"});
    let first = post(&mut db, cmd, q.clone()).unwrap();
    assert_eq!(first, json!({"id":"s1","identifier":"AB-123"}));
    assert_eq!(count_rows(&db, "students WHERE compact_key='ab123'"), 1);
    q["entityId"] = json!("s2");
    q["requestId"] = json!("dup");
    assert!(matches!(
        post(&mut db, cmd, q.clone()),
        Err(Error::Conflict("IDENTIFIER_UNAVAILABLE", _))
    ));
    q["entityId"] = json!("s1");
    q["requestId"] = json!("first");
    let mut second = q.clone();
    second["requestId"] = json!("second");
    second["expectedIdentifier"] = json!("AB-123");
    second["identifier"] = Value::Null;
    post(&mut db, cmd, second).unwrap();
    assert_eq!(post(&mut db, cmd, q).unwrap(), first);
    assert_eq!(count_rows(&db, "students WHERE compact_key='ab123'"), 0);
    assert_eq!(
        count_rows(&db, "command_audit WHERE action='correctHumanIdentifier'"),
        2
    );
}

#[edaya_foundation::scenario]
fn annual_profile_access_is_limited_by_active_class_and_year() {
    let mut db = school();
    enroll(&mut db);
    let path = "commands/upsert-student-academic-year-profile";
    for (student, year) in [("s1", "y1"), ("s2", "y1"), ("s1", "y2")] {
        post(
            &mut db,
            path,
            json!({"studentId":student,"academicYearId":year,"isRepeating":true}),
        )
        .unwrap();
    }
    db.execute_batch(r#"UPDATE profiles SET doc=json_set(doc,'$.grants',json('[{"permission":"STUDENT_READ","source":"manual","academicYearId":"y1","scopes":[{"kind":"class_group","classGroupId":"a"}]},{"permission":"STUDENT_MANAGE","source":"manual","academicYearId":"y1","scopes":[{"kind":"class_group","classGroupId":"a"}]}]')) WHERE kind='staff'"#).unwrap();
    let found = post(
        &mut db,
        "entities/student-academic-year-profiles/list",
        json!({}),
    )
    .unwrap();
    assert_eq!(found.as_array().unwrap().len(), 1);
    assert_eq!(found[0]["studentId"], "s1");
    for (student, year) in [("s2", "y1"), ("s1", "y2")] {
        assert_eq!(
            post(
                &mut db,
                path,
                json!({"studentId":student,"academicYearId":year,"isRepeating":false})
            ),
            Err(Error::Forbidden)
        );
    }
}

#[edaya_foundation::scenario]
fn people_directories_sort_before_paging_and_drop_previously_visible_staff_after_revocation() {
    let mut db = curriculum_school();
    for (id, first, last, active) in [("zed", "Zed", "Able", false), ("bea", "Bea", "West", true)] {
        for path in [
            "commands/register-staff-member",
            "commands/register-teacher",
        ] {
            let mut person = json!({"schoolId":"eden","id":id,"requestId":format!("{path}-{id}"),"firstName":first,"lastName":last,"sendAccountInvitation":false,"isActive":active});
            if path.ends_with("member") {
                person["profileRole"] = json!("secretary");
            }
            post(&mut db, path, person).unwrap();
        }
    }
    let staff = "directory/staff";
    let teachers = "directory/teachers";
    for (path, key) in [(staff, "staff"), (teachers, "teachers")] {
        let roster = request(&mut db, "GET", path, json!({"sort":"roster","limit":1})).unwrap();
        assert_eq!(roster["total"], 3);
        assert_eq!(roster[key][0]["id"], "zed");
        let by_name = request(
            &mut db,
            "GET",
            path,
            json!({"sort":"name","sortDir":"desc","limit":1}),
        )
        .unwrap();
        assert_eq!(by_name[key][0]["id"], "zed");
        let result = request(&mut db, "GET", path, json!({"q":"WEST"})).unwrap();
        assert_eq!(result["total"], 1);
        assert_eq!(result[key][0]["id"], "bea");
        assert!(matches!(
            request(&mut db, "GET", path, json!({"limit":101})),
            Err(Error::Invalid(_))
        ));
    }
    let page = request(
        &mut db,
        "GET",
        teachers,
        json!({"sort":"status","status":"inactive"}),
    )
    .unwrap();
    assert_eq!(page["total"], 1);
    assert_eq!(page["teachers"][0]["id"], "zed");
    let roles = request(&mut db, "GET", staff, json!({"sort":"role","limit":1})).unwrap();
    assert_eq!(roles["staff"][0]["id"], "staff-id");
    db.execute_batch(
        "UPDATE school SET doc=json_remove(doc,'$.ownerSubjectId');
        UPDATE profiles SET doc=json_set(doc,'$.grants',json('[]')) WHERE actor='staff-id'",
    )
    .unwrap();
    let own = request(&mut db, "GET", staff, json!({})).unwrap();
    assert_eq!(own["total"], 1);
    assert_eq!(own["staff"][0]["id"], "staff-id");
    assert_eq!(
        request(&mut db, "GET", staff, json!({"sort":"classes"})),
        Err(Error::Forbidden)
    );
    assert_eq!(
        request(&mut db, "GET", teachers, json!({})),
        Err(Error::Forbidden)
    );
}

#[edaya_foundation::scenario]
fn assignment_references_must_agree_on_teacher_offering_class_and_year() {
    let mut db = curriculum_school();
    let path = "commands/assign-teacher";
    let valid = json!({"id":"extra","teacherId":"teacher-id","kind":"subject","classSubjectId":"literature-a","academicYearId":"y1","status":"active"});
    for (field, value, code) in [
        ("teacherId", "missing", "TEACHER_NOT_FOUND"),
        ("academicYearId", "missing", "ACADEMIC_YEAR_NOT_FOUND"),
        ("academicYearId", "y2", "CLASS_GROUP_NOT_FOUND"),
        ("classSubjectId", "unavailable", "CLASS_SUBJECT_NOT_FOUND"),
    ] {
        let mut request = valid.clone();
        request[field] = json!(value);
        let result = post(&mut db, path, request);
        assert!(
            matches!(&result,Err(Error::Conflict(c,_)) if *c==code),
            "{field}: {result:?}"
        );
        assert_eq!(count_rows(&db, "teacher_assignments WHERE id='extra'"), 0);
    }
    assert_eq!(post(&mut db, path, valid).unwrap()["classGroupId"], "a");
}
