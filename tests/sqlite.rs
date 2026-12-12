use edaya_domain::*;
use edaya_http::{SchoolRequest, dispatch};
use edaya_sqlite::{InitialSchool, SCHEMA, Sql, Store};
use rusqlite::{Connection, params_from_iter};
use serde_json::{Value, json};

struct Native<'a>(&'a Connection);
impl Sql for Native<'_> {
    fn documents(&self, sql: &str, args: &[&str]) -> Result<Vec<String>> {
        self.0
            .prepare(sql)
            .unwrap()
            .query_map(params_from_iter(args), |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .map_err(|_| Error::Storage)
    }
    fn execute(&self, sql: &str, args: &[&str]) -> Result<()> {
        self.0
            .execute(sql, params_from_iter(args))
            .map(|_| ())
            .map_err(|_| Error::Storage)
    }
}

#[cfg(feature = "local-fixtures")]
#[test]
fn standalone_client_history_initializes_both_schools() {
    let output = std::process::Command::new("node")
        .args([
            "--input-type=module",
            "-e",
            r#"
            import {seed} from './tests/client-school.mjs'
            import {readFileSync} from 'node:fs'
            const data = JSON.parse(readFileSync('tests/demo-ci.json'))
            const {schools} = await seed(data, async email => 'subject-' + email)
            process.stdout.write(JSON.stringify(schools))
        "#,
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let schools: Vec<InitialSchool> = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(schools.len(), 2);
    for (i, seed) in schools.iter().enumerate() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(SCHEMA).unwrap();
        seed.initialize(&Native(&db)).unwrap();
        for (table, expected) in [
            ("enrollments", 30),
            ("subject_enrollments", 210),
            ("grade_scores", 162),
            ("report_cards", 30),
            ("class_subject_progress", 3),
            ("attachments", 30),
        ] {
            let n: i64 = db
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
                .unwrap();
            assert_eq!(n, if i == 0 { expected } else { 0 }, "{table}");
        }
    }
}

fn school() -> Connection {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
    db.execute_batch(SCHEMA).unwrap();
    let fixtures: Vec<InitialSchool> = serde_json::from_str(include_str!("schools.json")).unwrap();
    fixtures[0].initialize(&Native(&db)).unwrap();
    db
}
fn post(db: &mut Connection, path: &str, payload: Value) -> Result<Value> {
    request(db, "POST", path, payload)
}
fn request(db: &mut Connection, method: &str, path: &str, payload: Value) -> Result<Value> {
    let tx = db.transaction().unwrap();
    let school = SchoolId::new("eden")?;
    let repo = Store::open(Native(&tx), &school)?;
    let request = SchoolRequest {
        policy: None,
        school,
        method: method.into(),
        path: if path.starts_with("internal-") {
            path.into()
        } else {
            format!("/core/{path}")
        },
        principal: Principal {
            subject: SubjectId::new("owner")?,
            assurance: Assurance::Verified,
            teacher_scope: None,
        },
        actor: Some(ActorId::new("staff-id")?),
        kind: Some(Kind::Staff),
        year: None,
        body: payload,
    };
    let out = dispatch(&repo, request, "2026-09-01T08:30:00.000Z".parse().unwrap())?;
    tx.commit().unwrap();
    Ok(out)
}
fn enroll(db: &mut Connection) {
    post(
        db,
        "commands/enroll-student",
        json!({"studentId":"s1","classGroupId":"a","id":"e1"}),
    )
    .unwrap();
}
fn submission() -> Value {
    json!({"requestId":"once","expectedVersion":0,"occurrence":{"kind":"daily","classGroupId":"a","date":"2026-09-02"},
        "entries":[{"status":"present","studentId":"s1"}]})
}
const SUBMIT: &str = "commands/submit-attendance";
fn assert_counts(db: &Connection, expected: i64) {
    for table in [
        "attendance_sheets",
        "attendance_marks",
        "mark_history",
        "command_receipts",
        "command_audit",
        "command_outbox",
    ] {
        let n: i64 = db
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, expected, "{table}");
    }
}

#[test]
fn retry_after_lost_response_is_atomic_and_rechecks_access() {
    let mut db = school();
    enroll(&mut db);
    let first = post(&mut db, SUBMIT, submission()).unwrap();
    let replay = post(&mut db, SUBMIT, submission()).unwrap();
    assert_eq!(first, replay);
    assert_counts(&db, 1);
    let mut different = submission();
    different["entries"][0]["status"] = json!("late");
    assert!(matches!(
        post(&mut db, SUBMIT, different),
        Err(Error::Conflict("COMMAND_REPLAY_CONFLICT", _))
    ));
    db.execute(
        "UPDATE profiles SET doc=json_set(doc,'$.grants',json('[]')) WHERE kind='staff'",
        [],
    )
    .unwrap();
    assert_eq!(post(&mut db, SUBMIT, submission()), Err(Error::Forbidden));
    assert_counts(&db, 1);
}
#[test]
fn late_failure_rolls_back_a_whole_call_including_the_receipt() {
    let mut db = school();
    enroll(&mut db);
    db.execute_batch("CREATE TEMP TRIGGER fail BEFORE INSERT ON command_outbox BEGIN SELECT RAISE(ABORT,'unavailable'); END;").unwrap();
    assert_eq!(post(&mut db, SUBMIT, submission()), Err(Error::Storage));
    assert_counts(&db, 0);
    db.execute_batch("DROP TRIGGER fail;").unwrap();
    post(&mut db, SUBMIT, submission()).unwrap();
    assert_counts(&db, 1);
}
#[test]
fn late_failure_cannot_orphan_a_student() {
    let mut db = school();
    enroll(&mut db);
    db.execute_batch("CREATE TEMP TRIGGER fail BEFORE INSERT ON enrollments BEGIN SELECT RAISE(ABORT,'full'); END;").unwrap();
    let promotion = json!({"enrollmentId":"e1","nextEnrollmentId":"e2","nextClassGroupId":"b","effectiveAt":"2027-09-01T00:00:00Z"});
    assert_eq!(
        post(&mut db, "commands/promote-student", promotion.clone()),
        Err(Error::Storage)
    );
    let roster = post(
        &mut db,
        "queries/get-attendance-roster",
        json!({"classGroupId":"a"}),
    )
    .unwrap();
    assert_eq!(roster["students"][0]["id"], "s1");
    db.execute_batch("DROP TRIGGER fail;").unwrap();
    let successor = post(&mut db, "commands/promote-student", promotion).unwrap();
    assert_eq!(successor["previousEnrollmentId"], "e1");
    assert_eq!(successor["enrollmentIndex"], 2);
    let picker = family_read(&db, "guardian/child-choices", json!({}), "y1").unwrap();
    assert_eq!(
        picker["children"][0],
        json!({"id":"s1","schoolId":"eden","firstName":"Ben",
        "lastName":"Test","status":"active","identifier":null,"photoUrl":null})
    );
    assert_eq!(picker["enrollments"][0]["academicYearId"], "y1");
    assert_eq!(picker["enrollments"][1]["academicYearId"], "y2");
    assert_eq!(
        family_read(&db, "entities/enrollments/list", json!({}), "y1")
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        1
    );
    // Attendance on an earlier date still belongs to the prior placement.
    post(&mut db, SUBMIT, submission()).unwrap();
    let mut after = submission();
    after["requestId"] = json!("after");
    after["occurrence"]["date"] = json!("2027-09-01");
    assert_eq!(post(&mut db, SUBMIT, after), Err(Error::Forbidden));
}

#[test]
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
#[test]
fn rejects_wrong_database_and_wrong_year() {
    let mut db = school();
    enroll(&mut db);
    assert!(matches!(
        Store::open(Native(&db), &SchoolId::new("other").unwrap()),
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
#[test]
fn lesson_requires_effective_subject_participation() {
    let mut db = school();
    enroll(&mut db);
    db.execute(
        "UPDATE classes SET doc=json_set(doc,'$.attendanceMode','session') WHERE id='a'",
        [],
    )
    .unwrap();
    let lesson = json!({"id":"lesson","classGroupId":"a","classSubjectId":"math","timetableTeacherIds":["teacher-id"],"startsAt":"2026-09-03T08:00:00Z"});
    db.execute("INSERT INTO lessons(doc) VALUES (?)", [lesson.to_string()])
        .unwrap();
    let mut input = submission();
    input["occurrence"] = json!({"kind":"lesson","lessonSessionId":"lesson"});
    assert_eq!(post(&mut db, SUBMIT, input.clone()), Err(Error::Forbidden));
    setup_subjects(&db);
    choose_subject(&db, "math", "e1");
    assert_eq!(post(&mut db, SUBMIT, input).unwrap()["id"], "lesson:lesson");
    assert_counts(&db, 1);
}
fn family_read(db: &Connection, path: &str, payload: Value, year: &str) -> Result<Value> {
    let school = SchoolId::new("eden")?;
    let repo = Store::open(Native(db), &school)?;
    dispatch(
        &repo,
        SchoolRequest {
            policy: None,
            school,
            method:
                if path.starts_with("guardian/") || path.starts_with("entities/class-groups/") {
                    "GET"
                } else {
                    "POST"
                }
                .into(),
            path: if path.starts_with("internal-") {
                path.into()
            } else {
                format!("/core/{path}")
            },
            principal: Principal {
                subject: SubjectId::new("owner")?,
                assurance: Assurance::Verified,
                teacher_scope: None,
            },
            actor: Some(ActorId::new("guardian-id")?),
            kind: Some(Kind::Guardian),
            year: Some(YearId::new(year)?),
            body: payload,
        },
        "2026-09-01T08:30:00.000Z".parse().unwrap(),
    )
}

#[test]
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

#[test]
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
fn platform_db() -> Connection {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
    db.execute_batch(edaya_sqlite::platform::SCHEMA).unwrap();
    let fixtures: edaya_sqlite::platform::InitialPlatform =
        serde_json::from_str(include_str!("platform.json")).unwrap();
    fixtures.initialize(&Native(&db)).unwrap();
    db
}

fn platform_call(db: &Connection, subject: &str, path: &str, body: Value) -> Result<Value> {
    let repo = edaya_sqlite::platform::PlatformStore::new(Native(db));
    let input = edaya_http::platform::PlatformRequest {
        method: "POST".into(),
        path: format!("/core/platform/{path}"),
        principal: Principal {
            subject: SubjectId::new(subject)?,
            assurance: Assurance::Verified,
            teacher_scope: None,
        },
        body,
    };
    edaya_http::platform::dispatch(&repo, input, "2026-10-31T08:30:00.000Z".parse().unwrap())
}

#[test]
fn admin_reports_distinct_active_schools_and_utc_cohort() {
    let db = platform_db();
    db.execute_batch("
        INSERT INTO daily_usage VALUES
         ('eden','2026-10-25','human',22),('eden','2026-10-30','human',54),('other','2026-10-02','human',5),
         ('paused','2026-10-01','human',1),('eden','2026-10-01','machine',43),('eden','2026-10-02','machine',11);
        INSERT INTO invitation_cohort VALUES
         ('a','2026-10-02T00:00:00.000Z','consumed','eden'),
         ('b','2026-10-31T08:30:00.000Z','open',null),
         ('c','2026-10-31T08:30:00.001Z','open',null);
        INSERT INTO support_cases(id,status) VALUES('a','open'),('b','closed');
        INSERT INTO platform_jobs(id,school,status,version,kind,failure_code) VALUES
         ('a','eden','failed',1,'document.render',null),
         ('b','eden','failed',1,'document.render','DELIVERY_UNCERTAIN'),
         ('c','paused','failed',1,'document.render',null);
    ").unwrap();
    let result = platform_call(&db, "admin", "metrics/overview", json!({})).unwrap();
    assert_eq!(
        result["metrics"],
        json!({
          "schools":3,"coverageStart":"2026-10-01","humanActive7":1,"humanActive30":2,"machineRequests30":11,
          "timeZone":"UTC","asOf":"2026-10-31T08:30:00.000Z",
          "invitationCohort":{"from":"2026-10-02T00:00:00.000Z","to":"2026-10-31T08:30:00.000Z","issued":2,"converted":1,"onboardingCompleted":1}
        })
    );
    assert_eq!(
        result["attention"],
        json!({"schools":1,"jobs":null,"support":null})
    );
    db.execute("UPDATE operators SET doc=json_set(doc,'$.permissions',json('[\"PLATFORM_OPERATIONS_READ\",\"PLATFORM_SUPPORT_READ\"]')) WHERE subject='admin'",[]).unwrap();
    assert_eq!(
        platform_call(&db, "admin", "metrics/attention", json!({})).unwrap(),
        json!({"schools":null,"jobs":1,"support":1})
    );
    assert_eq!(
        platform_call(&db, "admin", "metrics/overview", json!({})),
        Err(Error::Forbidden)
    );
    assert_eq!(
        platform_call(&db, "admin", "schools/list", json!({})),
        Err(Error::Forbidden)
    );
}

#[test]
fn platform_trend_zero_fills_dates_and_audits_authorized_reads() {
    let db = platform_db();
    db.execute_batch(
        "INSERT INTO delivery_summary VALUES ('a','2026-10-25T00:00:00.000Z',1,0,1),
        ('b','2026-10-25T10:00:00.000Z',0,1,0),('c','2026-10-24T23:59:59.999Z',0,1,0);",
    )
    .unwrap();
    let route = "metrics/deliveries";
    assert_eq!(
        platform_call(&db, "limited", route, json!({"days":7})),
        Err(Error::Forbidden)
    );
    let result = platform_call(&db, "admin", route, json!({"days":7})).unwrap();
    assert_eq!(
        result["daily"][0],
        json!({"date":"2026-10-25","total":2,"failed":1,"uncertain":1,"summaryOnly":1})
    );
    assert_eq!(result["daily"][6]["total"], 0);
    let audit: (i64, i64) = db
        .query_row(
            "SELECT count(*),sum(result_count) FROM inspection_reads",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(audit, (1, 2))
}
#[test]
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
        INSERT INTO dashboard_receipts VALUES('paid','y1','2026-12-21',99),('old','y1','2026-12-18',90);
        INSERT INTO dashboard_events VALUES('event','y1',NULL,'2026-12-25','Day off','holiday'),
            ('test','y1','p1','2026-12-27','Math','exam'),
            ('late','y1',NULL,'2027-01-01','Next week','holiday');
    ").unwrap();
    let request = json!({"schoolId":"eden","academicYearId":"y1","academicPeriodId":"p1","referenceDate":"2026-12-25"});
    let dashboard =
        |db: &mut Connection| post(db, "queries/get-school-overview", request.clone()).unwrap();
    db.execute("UPDATE profiles SET doc=json_remove(doc,(SELECT fullkey FROM json_each(profiles.doc,'$.grants') WHERE value->>'$.permission'='TIMETABLE_READ')) WHERE kind='staff'",[]).unwrap();
    let restricted = dashboard(&mut db);
    assert_eq!(restricted["kpis"]["studentCount"], 1);
    for field in [
        "overdueFeeCount",
        "publishedReportCardCount",
        "openIncidentCount",
        "incompleteGradingClassCount",
    ] {
        assert_eq!(restricted["kpis"][field], 0);
    }
    assert_eq!(restricted["upcoming"].as_array().unwrap().len(), 1);
    for key in [
        "REPORT_CARD_READ",
        "PAYMENT_READ",
        "DISCIPLINE_READ",
        "TIMETABLE_READ",
        "ASSESSMENT_READ",
        "GRADE_READ",
    ] {
        db.execute(
            "UPDATE profiles SET doc=json_insert(doc,'$.grants[#]',json(?)) WHERE kind='staff'",
            [
                json!({"permission":key,"source":"manual","scopes":[{"kind":"school"}]})
                    .to_string(),
            ],
        )
        .unwrap();
    }
    let full = dashboard(&mut db);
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
#[test]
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
    let ordered = |db: &mut Connection| {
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

#[test]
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
    let page = |db: &mut Connection, input: Value| request(db, "GET", "directory/students", input);
    let roster = |db: &mut Connection| {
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
    let scoped = |db: &mut Connection, s: &str| {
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
#[test]
fn operator_changes_recheck_access_and_revoke_support_atomically() {
    let mut db = platform_db();
    db.execute(
        "INSERT INTO support_grants(id,operator_id) VALUES ('grant','op-limited')",
        [],
    )
    .unwrap();
    let edit = json!({"id":"op-limited","active":false,"revision":1,"requestId":"manage-1",
        "permissions":["PLATFORM_SCHOOL_READ"],"reason":"End temporary assignment"});
    let change =
        |db: &Connection, body: Value| platform_call(db, "admin", "operators/update", body);
    db.execute_batch("CREATE TEMP TRIGGER reject_audit BEFORE INSERT ON administration_changes BEGIN SELECT RAISE(ABORT,'failed audit'); END;").unwrap();
    {
        let tx = db.transaction().unwrap();
        assert_eq!(change(&tx, edit.clone()), Err(Error::Storage));
        tx.rollback().unwrap();
    }
    let count = |db: &Connection, sql| {
        db.query_row::<i64, _, _>(sql, [], |row| row.get(0))
            .unwrap()
    };
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM support_grants WHERE revoked_at IS NULL"
        ),
        1
    );
    db.execute_batch("DROP TRIGGER reject_audit").unwrap();
    let first = change(&db, edit.clone()).unwrap();
    assert_eq!(first["revision"], 2);
    assert_eq!(change(&db, edit.clone()).unwrap(), first);
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM support_grants WHERE revoked_at IS NULL"
        ),
        0
    );
    assert_eq!(count(&db, "SELECT count(*) FROM administration_changes"), 1);
    let mut conflicting = edit.clone();
    conflicting["active"] = json!(true);
    assert!(matches!(
        change(&db, conflicting),
        Err(Error::Conflict("COMMAND_REPLAY_CONFLICT", _))
    ));
    db.execute(
        "UPDATE operators SET doc=json_set(doc,'$.permissions',json('[]')) WHERE subject='admin'",
        [],
    )
    .unwrap();
    assert_eq!(change(&db, edit), Err(Error::Forbidden));
}
#[test]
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

#[test]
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
#[test]
fn profile_creation_rolls_back_late_failure_and_checks_permissions_before_replay() {
    let mut db = school();
    let cmd = "commands/register-student";
    let input = json!({"schoolId":"eden","firstName":"Zoe","lastName":"Key","requestId":"test","identifier":"a-１"});
    db.execute_batch("CREATE TEMP TRIGGER reject_creation BEFORE INSERT ON command_audit BEGIN SELECT RAISE(ABORT,'audit failed'); END;").unwrap();
    assert_eq!(post(&mut db, cmd, input.clone()), Err(Error::Storage));
    assert_counts(&db, 0);
    let count = |db: &Connection| {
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
fn copy_class(db: &Connection, id: &str, name: &str) {
    db.execute("INSERT INTO classes(doc,label_key,id_key) SELECT json_set(doc,'$.id',?1,'$.name',?2),?3,?4 FROM classes WHERE id='a'",
        [id, name, &directory::french_sort_key(name).unwrap(), &directory::french_sort_key(id).unwrap()]).unwrap();
}
fn setup_subjects(db: &Connection) {
    copy_class(db, "parallel", "Other section");
    for (subject, optional, parallel) in [
        ("music", true, true),
        ("math", true, false),
        ("art", false, true),
    ] {
        let s = json!({"schoolId":"eden","academicYearId":"y1","gradeLevelId":"g0","name":subject,"id":subject,"categoryId":"cat","isOptional":optional,"createdAt":"2026-01-01T00:00:00Z"});
        db.execute("INSERT INTO subjects(doc) VALUES(?)", [s.to_string()])
            .unwrap();
        for (class, id) in [
            ("a", subject.to_string()),
            ("parallel", format!("{subject}-next")),
        ] {
            if !parallel && class == "parallel" {
                continue;
            }
            let offering = json!({"id":id,"subjectId":subject,"classGroupId":class,"isOffered":true,"createdAt":"2026-01-01T00:00:00Z"});
            db.execute(
                "INSERT INTO class_subjects(doc) VALUES(?)",
                [offering.to_string()],
            )
            .unwrap();
        }
    }
}
fn choose_subject(db: &Connection, offering: &str, placement: &str) {
    let data = json!({"id":format!("choice-{offering}"),"studentClassEnrollmentId":placement,"classSubjectId":offering,
        "source":"explicit","scope":"periods","periods":[{"periodId":"p1","activatedAt":"2026-09-02T00:00:00Z","startsAt":"2026-09-01T00:00:00Z","endsAt":"2026-12-01T00:00:00Z"}],
        "enrolledAt":"2026-09-02T00:00:00Z","createdAt":"2026-09-01T00:00:00Z"});
    db.execute(
        "INSERT INTO subject_enrollments(doc) VALUES(?)",
        [data.to_string()],
    )
    .unwrap();
}
#[test]
fn transfers_require_acknowledgement_and_carry_eligible_period_choices() {
    let mut db = school();
    setup_subjects(&db);
    enroll(&mut db);
    choose_subject(&db, "math", "e1");
    choose_subject(&db, "music", "e1");
    let cmd = "commands/transfer-student";
    let mut input = json!({"enrollmentId":"e1","nextClassGroupId":"parallel","nextEnrollmentId":"e2","effectiveAt":"2026-10-05T00:00:00Z"});
    let Err(Error::DroppedSubjects(unavailable)) = post(&mut db, cmd, input.clone()) else {
        panic!("missing acknowledgement")
    };
    assert_eq!(unavailable.len(), 1);
    assert_eq!(unavailable[0].subject_id.as_str(), "math");
    assert_eq!(
        post(&mut db, "entities/enrollments/one", json!({"id":"e1"})).unwrap()["status"],
        "active"
    );
    input["acknowledgedDroppedSubjectIds"] = json!(["math"]);
    post(&mut db, cmd, input).unwrap();
    let get = |offering: &str| -> Value {
        let doc: String = db
            .query_row(
                "SELECT doc FROM subject_enrollments WHERE offering=?",
                [offering],
                |r| r.get(0),
            )
            .unwrap();
        serde_json::from_str(&doc).unwrap()
    };
    let instant = "2026-10-05T00:00:00.000Z";
    assert_eq!(get("art")["endedAt"], instant);
    assert_eq!(get("music")["endedAt"], instant);
    assert_eq!(get("math")["endedAt"], instant);
    assert_eq!(get("art-next")["source"], "automatic");
    let next = get("music-next");
    assert_eq!(next["studentClassEnrollmentId"], "e2");
    assert_eq!(next["periods"][0]["activatedAt"], instant);
    assert_eq!(next["enrolledAt"], instant);
    assert_eq!(next["endedAt"], "2027-09-01T00:00:00.000Z");
}

#[test]
fn graduation_rolls_back_class_and_subject_closures_when_status_write_fails() {
    let mut db = school();
    setup_subjects(&db);
    enroll(&mut db);
    db.execute_batch("CREATE TEMP TRIGGER reject_graduation BEFORE UPDATE ON students BEGIN SELECT RAISE(ABORT,'failure'); END;").unwrap();
    let input = json!({"enrollmentId":"e1","effectiveAt":"2026-10-01T00:00:00Z"});
    assert_eq!(
        post(&mut db, "commands/graduate-student", input),
        Err(Error::Storage)
    );
    assert_eq!(
        post(&mut db, "entities/enrollments/one", json!({"id":"e1"})).unwrap()["status"],
        "active"
    );
    let end: String = db
        .query_row(
            "SELECT doc->>'$.endedAt' FROM subject_enrollments WHERE offering='art'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(end, "2027-09-01T00:00:00.000Z");
}
#[test]
fn guardian_directory_never_uses_student_details_without_a_student_grant() {
    let mut db = school();
    enroll(&mut db);
    let list = |db: &mut Connection, q| request(db, "GET", "directory/guardians", q);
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
#[test]
fn ended_assignments_and_inactive_teacher_block_the_same_session() {
    let mut db = school();
    enroll(&mut db);
    let ask = |path: &str, input: Value| -> Result<Value> {
        let school = SchoolId::new("eden")?;
        let repo = Store::open(Native(&db), &school)?;
        dispatch(
            &repo,
            SchoolRequest {
                policy: None,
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
#[test]
fn discipline_uses_the_session_school_and_rejects_a_conflicting_school() {
    let mut db = school();
    db.execute_batch("UPDATE school SET doc=json_set(doc,'$.ownerSubjectId','owner')")
        .unwrap();
    let cmd = "commands/configure-academic-discipline";
    let mut payload = json!({"id":"d1","schoolId":"other","name":"Mathematics","shortName":"Math","isActive":true});
    assert_eq!(post(&mut db, cmd, payload.clone()), Err(Error::Forbidden));
    payload["schoolId"] = json!("eden");
    assert_eq!(post(&mut db, cmd, payload).unwrap()["schoolId"], "eden");
}

#[test]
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
#[test]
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
#[test]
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
#[test]
fn revoked_or_relinked_staff_cannot_reuse_the_old_membership() {
    let mut db = school();
    let grants =
        |db: &mut Connection| request(db, "GET", "authorization/effective-grants", json!({}));
    let profiles =
        |db: &mut Connection| request(db, "GET", "authorization/profiles", json!({})).unwrap();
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
#[test]
fn assignment_target_permissions_match_the_complete_pinned_catalog() {
    let catalog: Value =
        serde_json::from_str(include_str!("../compatibility/permissions.json")).unwrap();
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

#[test]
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
    let call = |db: &mut Connection, id: &str| {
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
#[test]
fn rescheduling_preserves_saved_attendance_and_rolls_back_late_failure() {
    let mut db = school();
    enroll(&mut db);
    choose_subject(&db, "literature-a", "e1");
    db.execute(
        "UPDATE classes SET doc=json_set(doc,'$.attendanceMode','session') WHERE id='a'",
        [],
    )
    .unwrap();
    let mut input = submission();
    input["occurrence"] = json!({"kind":"lesson","lessonSessionId":"lesson-1"});
    let recorded = post(&mut db, SUBMIT, input).unwrap();
    let move_to = |db: &mut Connection, day: &str| {
        post(
            db,
            "commands/reschedule-occurrence",
            json!({
                "lessonSessionId":"lesson-1","startsAt":format!("{day}T09:00:00Z"),"endsAt":format!("{day}T10:00:00Z")
            }),
        )
    };
    assert!(matches!(
        move_to(&mut db, "2026-12-15"),
        Err(Error::Conflict("SUBJECT_ENROLLMENT_HISTORY_CONFLICT", _))
    ));
    db.execute_batch("CREATE TRIGGER block_move BEFORE UPDATE ON lessons BEGIN SELECT RAISE(ABORT,'late failure'); END;").unwrap();
    assert_eq!(move_to(&mut db, "2026-11-14"), Err(Error::Storage));
    let sheet = |db: &Connection| -> Value {
        let raw: String = db
            .query_row(
                "SELECT doc FROM attendance_sheets WHERE id='lesson:lesson-1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        serde_json::from_str(&raw).unwrap()
    };
    assert_eq!(sheet(&db), recorded);
    db.execute_batch("DROP TRIGGER block_move;").unwrap();
    move_to(&mut db, "2026-11-14").unwrap();
    let fixed = sheet(&db);
    assert_eq!(fixed["date"], "2026-11-14T09:00:00.000Z");
    assert_eq!(fixed["version"], 2);
    assert_eq!(fixed["status"], "submitted");
    assert_eq!(fixed["rosterStudentIds"], recorded["rosterStudentIds"]);
    assert_counts(&db, 1);
}
#[test]
fn admin_retry_and_audit_rollback_together() {
    let count = |db: &Connection, sql: &str| db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    let mut db = platform_db();
    db.execute_batch("INSERT INTO platform_jobs(id,school,status,version,kind,failure_code,attempts,updated_at)
        VALUES('queued','eden','failed',1,'grading.recalculate','TIMEOUT',2,'2026-10-30T12:00:00.000Z');
        CREATE TEMP TRIGGER refuse_audit BEFORE INSERT ON platform_audit BEGIN SELECT RAISE(ABORT,'audit fault'); END;").unwrap();
    let retry = json!({"schoolId":"eden","id":"queued","requestId":"requeue","reason":"Recompute the scores","updatedAt":"2026-10-30T12:00:00.000Z"});
    let execute = |db: &mut Connection| -> Result<Value> {
        let tx = db.transaction().unwrap();
        let r = platform_call(&tx, "auditor", "operations/retry", retry.clone())?;
        tx.commit().unwrap();
        Ok(r)
    };
    assert_eq!(execute(&mut db), Err(Error::Storage));
    let available =
        platform_call(&db, "auditor", "operations/list", json!({"retryable":true})).unwrap();
    assert_eq!(available["items"][0]["attempts"], 2);
    db.execute_batch("DROP TRIGGER refuse_audit;").unwrap();
    assert_eq!(execute(&mut db).unwrap(), json!({"accepted":true}));
    assert_eq!(execute(&mut db).unwrap(), json!({"accepted":true}));
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM platform_jobs WHERE status='pending' AND attempts=0 AND failure_code IS NULL"
        ),
        1
    );
    assert_eq!(count(&db, "SELECT count(*) FROM platform_audit"), 1);
}
#[test]
fn platform_cannot_inspect_delivery_without_an_audit_record() {
    let count = |db: &Connection, sql: &str| db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    let db = platform_db();
    let msg = json!({"id":"retained","schoolId":"eden","title":"Summary","body":"Contents","subjectId":"owner",
      "createdAt":"2026-10-30T00:00:00.000Z","updatedAt":"2026-10-30T00:00:00.000Z"});
    db.execute(
        "INSERT INTO message_deliveries(doc) VALUES(?)",
        [msg.to_string()],
    )
    .unwrap();
    let q = json!({"schoolId":"eden","deliveryId":"retained"});
    let inspect = || platform_call(&db, "admin", "notification-deliveries/inspect", q.clone());
    db.execute_batch("CREATE TEMP TRIGGER refuse_read_audit BEFORE INSERT ON delivery_reads BEGIN SELECT RAISE(ABORT,'read audit unavailable'); END;").unwrap();
    assert!(matches!(inspect(), Err(Error::Storage)));
    assert!(matches!(
        platform_call(&db, "admin", "notification-deliveries/list", json!({})),
        Err(Error::Storage)
    ));
    db.execute_batch("DROP TRIGGER refuse_read_audit;").unwrap();
    assert!(matches!(
        platform_call(&db, "limited", "notification-deliveries/inspect", q.clone()),
        Err(Error::Forbidden)
    ));
    let result = inspect().unwrap();
    assert_eq!(result["detail"], "summary_only");
    assert_eq!(result["contactsMasked"], true);
    assert!(result.get("job").is_none());
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM delivery_reads WHERE delivery='retained' AND school='eden' AND actor='op-admin' AND subject='admin' AND result_count=1"
        ),
        1
    );
}
#[test]
fn chat_replay_rechecks_relationships_and_late_failure_leaves_no_message() {
    let mut db = school();
    enroll(&mut db);
    let input = json!({"requestId":"family","destination":"teacher","studentId":"s1","teacherId":"teacher-id","body":"When?","subject":"Trip"});
    let start = |db: &mut Connection| -> Result<Value> {
        let tx = db.transaction().unwrap();
        let value = family_read(&tx, "commands/start-conversation", input.clone(), "y1")?;
        tx.commit().unwrap();
        Ok(value)
    };
    db.execute_batch("CREATE TEMP TRIGGER outbox_failure BEFORE INSERT ON command_outbox BEGIN SELECT RAISE(ABORT,'outbox failure'); END;").unwrap();
    assert!(matches!(start(&mut db), Err(Error::Storage)));
    let count = |db: &Connection, table: &str| {
        db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| {
            r.get::<_, u32>(0)
        })
        .unwrap()
    };
    let tables = [
        "conversations",
        "conversation_notes",
        "command_outbox",
        "command_receipts",
        "command_audit",
    ];
    for table in tables {
        assert_eq!(count(&db, table), 0, "{table}");
    }
    db.execute_batch("DROP TRIGGER outbox_failure;").unwrap();
    let thread = start(&mut db).unwrap();
    assert_eq!(start(&mut db).unwrap(), thread);
    for table in tables {
        assert_eq!(count(&db, table), 1, "{table}");
    }
    let query = json!({"conversationId":thread["id"]});
    db.execute_batch("UPDATE teacher_assignments SET doc=json_set(doc,'$.status','ended');
        INSERT INTO teacher_assignments(doc) SELECT json_set(doc,'$.id','replacement','$.status','active') FROM teacher_assignments WHERE id='home-a';").unwrap();
    let teacher_read = |db: &Connection| -> Result<Value> {
        let school = SchoolId::new("eden")?;
        let repo = Store::open(Native(db), &school)?;
        dispatch(
            &repo,
            SchoolRequest {
                policy: None,
                school,
                method: "POST".into(),
                path: "/core/queries/get-conversation".into(),
                principal: Principal {
                    subject: SubjectId::new("t-account")?,
                    assurance: Assurance::Verified,
                    teacher_scope: None,
                },
                actor: Some(ActorId::new("teacher-id")?),
                kind: Some(Kind::Teacher),
                year: Some(YearId::new("y1")?),
                body: query.clone(),
            },
            "2026-09-01T08:32:00Z".parse().unwrap(),
        )
    };
    assert!(matches!(teacher_read(&db), Err(Error::Forbidden)));
    let detail = family_read(&db, "queries/get-conversation", query.clone(), "y1").unwrap();
    assert_eq!(detail["conversation"]["allowedActions"]["reply"], false);
    db.execute_batch("DELETE FROM guardian_links WHERE student='s1';")
        .unwrap();
    assert!(matches!(start(&mut db), Err(Error::Forbidden)));
    assert!(matches!(
        family_read(&db, "queries/get-conversation", query, "y1"),
        Err(Error::Forbidden)
    ));
    assert_eq!(
        family_read(&db, "queries/list-conversations", json!({}), "y1").unwrap()["total"],
        0
    );
}
#[test]
fn contact_proofs_are_bounded_by_profile_time_and_attempts() {
    use edaya_application::messaging::Messaging;
    use edaya_domain::messaging::*;
    let db = platform_db();
    let platform = edaya_sqlite::platform::PlatformStore::new(Native(&db));
    let store = platform.messaging();
    let start = "2026-10-01T00:00:00Z".parse::<Instant>().unwrap();
    let scope = |school: &str| Account {
        kind: Kind::Guardian,
        school_id: SchoolId::new(school).unwrap(),
        subject_id: SubjectId::new("owner").unwrap(),
        profile_id: ActorId::new("guardian-id").unwrap(),
    };
    let reserve = |school: &str, second: i64| {
        store
            .reserve(
                &scope(school),
                Start {
                    kind: Medium::Email,
                    value: "school@example.test".into(),
                    locale: Language::Fr,
                },
                start + chrono::Duration::seconds(second),
            )
            .unwrap()
    };
    let confirm = |school: &str, c: &Challenge, code: &str, second: i64| {
        store
            .confirm(
                &scope(school),
                Confirm {
                    challenge: c.challenge.clone(),
                    code: code.into(),
                },
                start + chrono::Duration::seconds(second),
            )
            .unwrap()
    };
    let first = reserve("eden", 0).unwrap();
    assert!(reserve("other", 60).is_none());
    assert!(confirm("other", &first, &first.code, 1).is_none());
    let wrong = if first.code == "999999" {
        "999998"
    } else {
        "999999"
    };
    for i in 1..=5 {
        assert!(confirm("eden", &first, wrong, i).is_none())
    }
    assert!(confirm("eden", &first, &first.code, 10).is_none());
    let next = reserve("eden", 61).unwrap();
    assert!(confirm("eden", &next, &next.code, 361).is_none());
    let previous = reserve("eden", 362).unwrap();
    let latest = reserve("eden", 423).unwrap();
    assert!(confirm("eden", &previous, &previous.code, 424).is_none());
    assert!(confirm("eden", &latest, &latest.code, 424).is_some());
    assert!(confirm("eden", &latest, &latest.code, 425).is_none());
    assert!(reserve("eden", 484).is_some());
    assert!(reserve("other", 545).is_none());
    assert!(reserve("other", 3601).is_some());
}
#[test]
fn device_rotation_replaces_only_one_installation() {
    let db = school();
    let register = |id: &str, token: &str| {
        family_read(
            &db,
            "commands/register-push-device",
            json!({"appId":"guardian","installationId":id,"token":token}),
            "y1",
        )
        .unwrap()
    };
    register("device-a", "old");
    register("device-b", "second");
    register("device-a", " rotated ");
    let tokens = || {
        db.query_row("SELECT group_concat(token,',' ORDER BY installation) FROM push_devices WHERE subject='owner' AND provider='fcm' AND app='guardian' AND profile='guardian-id'",[],|row|row.get::<_,String>(0)).unwrap()
    };
    assert_eq!(tokens(), "rotated,second");
    for _ in 0..2 {
        family_read(
            &db,
            "commands/unregister-push-device",
            json!({"appId":"guardian","installationId":"device-a"}),
            "y1",
        )
        .unwrap();
    }
    assert_eq!(tokens(), "second");
}
#[test]
fn integration_secrets_stay_out_of_storage_and_rotation_is_atomic() {
    let mut db = platform_db();
    let command = json!({"requestId":"new","schoolId":"eden","clientId":"sync","accessClass":"read","actionScopes":["STUDENT_READ"],"expiresAt":null});
    let created = platform_call(&db, "auditor", "integrations/create", command.clone()).unwrap();
    let id = created["id"].as_str().unwrap();
    let secret = created["apiKey"].as_str().unwrap();
    let stored = |db: &Connection| {
        db.query_row(
            "SELECT key_hash,doc FROM integrations WHERE id=?",
            [id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .unwrap()
    };
    let before = stored(&db);
    assert_eq!(before.0.len(), 64);
    assert!(!before.1.contains(secret));
    let receipt: String = db
        .query_row(
            "SELECT result FROM administration_changes WHERE command='platform.integration.create'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&receipt).unwrap(),
        json!({"id":id})
    );
    assert!(matches!(
        platform_call(&db, "auditor", "integrations/create", command),
        Err(Error::Conflict("SECRET_ALREADY_DISPLAYED", _))
    ));
    db.execute_batch("CREATE TEMP TRIGGER abort_rotation BEFORE INSERT ON platform_audit BEGIN SELECT RAISE(ABORT,'audit unavailable'); END;").unwrap();
    let rotate = |db: &mut Connection| -> Result<Value> {
        let tx = db.transaction().unwrap();
        let result = platform_call(
            &tx,
            "auditor",
            "integrations/rotate",
            json!({"id":id,"revision":1,"reason":"Routine rotation","requestId":"rotate"}),
        )?;
        tx.commit().unwrap();
        Ok(result)
    };
    assert!(matches!(rotate(&mut db), Err(Error::Storage)));
    assert_eq!(before, stored(&db));
    db.execute_batch("DROP TRIGGER abort_rotation").unwrap();
    let after = rotate(&mut db).unwrap();
    assert_ne!(secret, after["apiKey"]);
    assert_ne!(before.0, stored(&db).0);
}
#[test]
fn time_limited_support_rechecks_ownership_and_expiry_after_reading_school_data() {
    let db = platform_db();
    let create=platform_call(&db,"auditor","support/create",json!({"schoolId":"eden","requestId":"create","subject":"Schedule","description":"Needs help"})).unwrap();
    let granted=platform_call(&db,"auditor","support/request-access",json!({"caseId":create["id"],"minutes":1,"requestId":"request","actions":["school.summary"]})).unwrap();
    let decide = |school: &str, subject: &str| {
        let manager =
            json!({"subject":subject,"schoolId":school,"staffId":"staff-id","configure":true});
        let command =
            json!({"id":granted["id"],"requestId":"approve","decision":"approve","revision":1});
        let repo = edaya_sqlite::platform::PlatformStore::new(Native(&db));
        let req = edaya_http::platform::PlatformRequest {
            method: "POST".into(),
            path: "internal-school-support".into(),
            principal: Principal {
                subject: SubjectId::new(subject).unwrap(),
                assurance: Assurance::Verified,
                teacher_scope: None,
            },
            body: json!([manager, "decide-access", command]),
        };
        edaya_http::platform::dispatch(&repo, req, "2026-10-31T08:30:01Z".parse().unwrap())
    };
    assert!(matches!(decide("other", "owner"), Err(Error::Forbidden)));
    assert!(matches!(decide("eden", "different"), Err(Error::Forbidden)));
    assert_eq!(decide("eden", "owner").unwrap()["status"], "approved");
    let q = json!({"grantId":granted["id"],"requestId":"read","action":"school.summary"});
    let permit = platform_call(&db, "auditor", "support/read", q.clone()).unwrap();
    assert_eq!(permit["school"], "eden");
    let finish = |when: &str| {
        let repo = edaya_sqlite::platform::PlatformStore::new(Native(&db));
        let req = edaya_http::platform::PlatformRequest {
            method: "POST".into(),
            path: "internal-finish-support".into(),
            principal: Principal {
                subject: SubjectId::new("auditor").unwrap(),
                assurance: Assurance::Verified,
                teacher_scope: None,
            },
            body: json!([q, "Summary"]),
        };
        edaya_http::platform::dispatch(&repo, req, when.parse().unwrap())
    };
    assert!(matches!(
        finish("2026-10-31T08:31:00Z"),
        Err(Error::Forbidden)
    ));
    db.execute_batch(
        "UPDATE tenants SET doc=json_set(doc,'$.ownerSubjectId','changed') WHERE id='eden';",
    )
    .unwrap();
    assert!(matches!(
        finish("2026-10-31T08:30:59Z"),
        Err(Error::Forbidden)
    ));
    let count: i64 = db
        .query_row(
            "SELECT count(*) FROM platform_audit WHERE action='support.access.read'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 0);
}
#[test]
fn ownership_is_recoverable_after_school_commit_and_rechecks_membership() {
    use edaya_application::{
        claims::{self, Claims},
        invitation::Invitations,
    };
    use edaya_domain::{
        claims::{Acceptance, Decision},
        invitation::{Command, Issue},
        support::Manager,
    };
    use edaya_sqlite::platform::PlatformStore;
    let now: Instant = "2026-10-31T08:30:00.000Z".parse().unwrap();
    let subject = SubjectId::new("owner").unwrap();
    let school_id = SchoolId::new("eden").unwrap();
    let principal = Principal {
        subject: subject.clone(),
        teacher_scope: None,
        assurance: Assurance::Verified,
    };
    let manager = || {
        Some(Manager {
            subject: subject.clone(),
            staff_id: ActorId::new("staff-id").unwrap(),
            school_id: school_id.clone(),
            configure: true,
        })
    };
    let platform = platform_db();
    let db = school();
    db.execute_batch("UPDATE school SET doc=json_set(doc,'$.ownerSubjectId','owner')")
        .unwrap();
    let repo = PlatformStore::new(Native(&platform));
    let local = Store::open(Native(&db), &school_id).unwrap();
    let vault = edaya_http::invitation::Security(Some("fixture-key"));
    let issue = Invitations::open(&repo, &principal, manager(), true, now)
        .unwrap()
        .execute(
            Command::Issue(Issue {
                request_id: "transfer".into(),
                email: "owner2@example.test".into(),
                locale: Default::default(),
                retain_outgoing_staff: true,
            }),
            &vault,
        )
        .unwrap();
    let mut command = Acceptance {
        id: issue.id.clone(),
        subject_id: SubjectId::new("owner2").unwrap(),
        request_id: "attempt".into(),
        version: 1,
    };
    db.execute_batch("INSERT INTO staff_members(doc) SELECT json_set(doc,'$.id','other-id','$.subjectId','owner2','$.isActive',json('false')) FROM staff_members WHERE id='staff-id'").unwrap();
    let plan = claims::accept(&repo, command.clone(), now)
        .unwrap()
        .unwrap();
    let rejected = claims::apply(&local, &plan).unwrap();
    assert!(rejected == Decision::Inactive);
    assert!(
        claims::finalize(&repo, &plan, rejected, now)
            .unwrap()
            .check()
            .is_err()
    );
    assert!(repo.outstanding(None).unwrap().is_none());
    db.execute_batch(
        "UPDATE staff_members SET doc=json_set(doc,'$.isActive',json('true')) WHERE id='other-id'",
    )
    .unwrap();
    command.request_id = "accept".into();
    let plan = claims::accept(&repo, command.clone(), now)
        .unwrap()
        .unwrap();
    assert!(Invitations::open(&repo, &principal, manager(), true, now).is_err());
    assert!(claims::apply(&local, &plan).unwrap() == Decision::Accepted);
    // The response was lost. Resume from persisted state on both sides.
    let recovered = repo.outstanding(None).unwrap().unwrap();
    let result = claims::apply(&local, &recovered).unwrap();
    assert!(result == Decision::Accepted);
    claims::finalize(&repo, &recovered, result, now)
        .unwrap()
        .check()
        .unwrap();
    assert!(claims::accept(&repo, command, now).unwrap().is_none());
    assert!(repo.outstanding(None).unwrap().is_none());
    assert!(Invitations::open(&repo, &principal, manager(), false, now).is_err());
    let outgoing =
        edaya_application::current_session(&local, &school_id, &principal, Default::default(), now)
            .unwrap();
    assert!(
        outgoing
            .actor
            .profile()
            .grants
            .iter()
            .all(|g| g.source != "owner")
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM staff_members", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        2
    );
    assert_eq!(platform.query_row("SELECT count(*) FROM platform_audit WHERE action='school.ownership-transfer.accept'",[],|r|r.get::<_,i64>(0)).unwrap(),1);
}
#[test]
fn grant_discovery_requires_a_single_profile_and_onboarding_requires_staff() -> Result<()> {
    use edaya_application::{identities, implicit_identity};
    let db = school();
    let school = Store::open(Native(&db), &SchoolId::new("eden")?)?;
    let discover = |subject| {
        identities(
            &school,
            &Principal {
                subject: SubjectId::new(subject)?,
                assurance: Assurance::Verified,
                teacher_scope: None,
            },
            "2026-09-01T08:30:00.000Z".parse().unwrap(),
        )
    };
    let teacher = discover("t-account")?;
    assert_eq!(
        implicit_identity(teacher.clone(), false)?.kind,
        Kind::Teacher
    );
    assert!(matches!(
        implicit_identity(teacher, true),
        Err(Error::Forbidden)
    ));
    let mixed = discover("owner")?;
    assert_eq!(implicit_identity(mixed.clone(), true)?.kind, Kind::Staff);
    assert!(matches!(
        implicit_identity(mixed, false),
        Err(Error::Forbidden)
    ));
    assert!(matches!(
        implicit_identity(discover("unknown")?, false),
        Err(Error::Forbidden)
    ));
    Ok(())
}

#[test]
fn link_actor_subject_is_unique_school_scoped_and_discoverable() -> Result<()> {
    use edaya_application::projection::{SchoolChanges, ingest};
    use edaya_sqlite::platform::PlatformStore;
    let mut db = school();
    let id = SchoolId::new("eden")?;
    let path = "commands/link-actor-subject";
    let link = json!({"subjectId":"reviewer","staffMemberId":"review-staff"});
    for staff in ["review-staff", "other-staff"] {
        post(
            &mut db,
            "commands/register-staff-member",
            json!({"requestId":staff,"id":staff,"schoolId":"eden","firstName":"Marks","lastName":"Reviewer",
                "isActive":true,"accountKind":"human","email":format!("{staff}@example.test")}),
        )?;
    }
    assert!(
        post(
            &mut db,
            path,
            json!({"subjectId":"reviewer","studentId":"s1","staffMemberId":"review-staff"})
        )
        .is_err()
    );
    assert!(
        post(
            &mut db,
            path,
            json!({"subjectId":"reviewer","staffMemberId":"missing"})
        )
        .is_err()
    );
    let result = post(&mut db, path, link.clone())?;
    assert_eq!(result["kind"], "staff");
    assert_eq!(result["entity"]["subjectId"], "reviewer");
    assert_eq!(post(&mut db, path, link)?, result);
    assert!(matches!(
        post(
            &mut db,
            path,
            json!({"subjectId":"other","staffMemberId":"review-staff"})
        ),
        Err(Error::Conflict("ACTOR_SUBJECT_ALREADY_LINKED", _))
    ));
    assert!(matches!(
        post(
            &mut db,
            path,
            json!({"subjectId":"reviewer","staffMemberId":"other-staff"})
        ),
        Err(Error::Conflict("SUBJECT_ID_ALREADY_LINKED", _))
    ));
    let school = Store::open(Native(&db), &id)?;
    let platform = platform_db();
    let index = PlatformStore::new(Native(&platform));
    let now: Instant = "2026-09-01T08:30:00.000Z".parse().unwrap();
    for _ in 0..2 {
        ingest(&index, school.changes(&id)?.unwrap(), now)?;
    }
    let count: i64 = platform
        .query_row(
            "SELECT count(*) FROM membership_index WHERE subject='reviewer' AND school='eden'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 1);
    db.execute(
        "UPDATE profiles SET doc=json_set(doc,'$.grants',json('[]')) WHERE actor='staff-id'",
        [],
    )
    .unwrap();
    assert!(matches!(
        post(
            &mut db,
            path,
            json!({"subjectId":"unprivileged","staffMemberId":"other-staff"})
        ),
        Err(Error::Forbidden)
    ));
    Ok(())
}

#[test]
fn profile_invitation_rolls_back_with_registration_and_late_index_writes_cannot_reopen_it() {
    use edaya_application::{
        link::{self, Local},
        platform::capabilities,
    };
    use edaya_sqlite::platform::PlatformStore;
    let platform = platform_db();
    let index = PlatformStore::new(Native(&platform));
    let mut db = school();
    db.execute_batch("UPDATE school SET doc=json_set(doc,'$.ownerSubjectId','owner');
       CREATE TRIGGER abort_delivery BEFORE INSERT ON profile_invitations BEGIN SELECT raise(ABORT,'no delivery'); END;").unwrap();
    let id = SchoolId::new("eden").unwrap();
    let now: Instant = "2026-09-01T08:30:00.000Z".parse().unwrap();
    let issue = |db: &mut Connection| -> Result<Value> {
        let tx = db.transaction().unwrap();
        let context = SchoolRequest {
            policy: Some(Box::new(capabilities(&index, &id)?)),
            school: id.clone(),
            actor: Some(ActorId::new("staff-id")?),
            kind: Some(Kind::Staff),
            year: None,
            principal: Principal {
                subject: SubjectId::new("owner")?,
                assurance: Assurance::Verified,
                teacher_scope: None,
            },
            path: "/core/commands/register-guardian".into(),
            method: "POST".into(),
            body: json!({"id":"new-offer","requestId":"request","firstName":"Kat","lastName":"Jones","schoolId":"eden","email":"recipient@example.test","sendAccountInvitation":true}),
        };
        let result = edaya_http::with_delivery(
            &Store::open(Native(&tx), &id)?,
            context,
            now,
            Some("fixture-key"),
            communications::DeliveryMethods {
                email: true,
                ..Default::default()
            },
        )?;
        tx.commit().unwrap();
        Ok(result)
    };
    assert_eq!(issue(&mut db), Err(Error::Storage));
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM guardians WHERE id='new-offer'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
    db.execute_batch("DROP TRIGGER abort_delivery").unwrap();
    assert_eq!(issue(&mut db).unwrap(), issue(&mut db).unwrap());
    let local = Store::open(Native(&db), &id).unwrap();
    let dirty = local.unpublished_invites().unwrap();
    assert_eq!(dirty.len(), 1);
    let route = &dirty[0];
    let key = edaya_http::invitation::Security(Some("fixture-key"));
    let work = link::claim(&local, &route.id, &key, now).unwrap().unwrap();
    assert!(
        !serde_json::to_string(route)
            .unwrap()
            .contains("recipient@example.test")
    );
    assert!(link::claim(&local, &route.id, &key, now).unwrap().is_none());
    assert!(local.envelope(&route.id).unwrap().is_none());
    assert!(
        !db.query_row("SELECT doc FROM profile_invitations", [], |r| r
            .get::<_, String>(0))
            .unwrap()
            .contains(&work.token)
    );
    local.confirm_invites(&dirty).unwrap();
    assert_eq!(local.unpublished_invites().unwrap().len(), 1);
    let expiry = local.invite(&route.id).unwrap().unwrap().expires_at;
    assert!(
        link::review(&local, &route.id, true, expiry)
            .unwrap()
            .is_none()
    );
    let mut current = local.invite(&route.id).unwrap().unwrap();
    current.mark_revoked().unwrap();
    local.update_invite(&current).unwrap();
    let updated = local.unpublished_invites().unwrap();
    index.publish_invites(&id, &updated).unwrap();
    index.publish_invites(&id, &dirty).unwrap();
    assert!(index.queued_invites().unwrap().is_empty());
    assert!(
        index
            .invitation_schools(std::slice::from_ref(&route.contact), None, now)
            .unwrap()
            .is_empty()
    );
    local.confirm_invites(&updated).unwrap();
    assert!(local.unpublished_invites().unwrap().is_empty());
}
#[test]
fn school_provision_recovers_between_commits_and_writes_one_curriculum() -> Result<()> {
    use edaya_application::{
        claims,
        invitation::{InvitationStore, Invitations},
        onboarding::Admissions,
        platform::Administration,
    };
    use edaya_domain::{
        claims::Acceptance,
        invitation::{Action, Change, Command, Issue, Purpose},
        onboarding::Admission,
    };
    use edaya_http::{onboarding as api, platform::PlatformRequest};
    use edaya_sqlite::platform::PlatformStore;
    fn clock() -> Instant {
        "2026-10-31T08:30:00.000Z".parse().unwrap()
    }
    let platform = platform_db();
    let repo = PlatformStore::new(Native(&platform));
    let principal = |id: &str| Principal {
        subject: SubjectId::new(id).unwrap(),
        assurance: Assurance::Verified,
        teacher_scope: None,
    };
    let vault = edaya_http::invitation::Security(Some("test"));
    let admin = Invitations::open(&repo, &principal("auditor"), None, true, clock())?;
    let issue = admin.execute(
        Command::Issue(Issue {
            email: "creator@example.test".into(),
            request_id: "initial".into(),
            locale: Default::default(),
            retain_outgoing_staff: false,
        }),
        &vault,
    )?;
    let owner = principal("creator");
    claims::accept(
        &repo,
        Acceptance {
            id: issue.id.clone(),
            request_id: "accepted".into(),
            subject_id: owner.subject.clone(),
            version: 1,
        },
        clock(),
    )?;
    let school = SchoolId::new("2509ca50-6bd8-473e-8803-98ec1aaedbd0")?;
    let command = json!({"schoolId":school,"requestId":"fc03c653-fd66-40ea-b9fa-67d41a66bbd7","creationInvitationId":issue.id,
        "school":{"name":"Replay","city":"Abidjan","timeZone":"Africa/Abidjan","country":"CI","academicYearLabel":"2026-2027","academicYearStart":"2026-09-01","academicYearEnd":"2027-07-03","periodType":"trimester","periods":[{"label":"T1","start":"2026-09-01","end":"2026-12-19"}]},
        "structure":{"templates":["ci-college"],"levels":[{"gradeLevelId":"ci-college:4EME","classCount":2,"capacity":30}]},
        "invites":[{"email":"marie.nina@example.org","role":"cpe"}]});
    let submission = api::submission("/core/onboarding/provision", command)?;
    let operation = |path: &str, body: Value| {
        api::administration(
            &repo,
            PlatformRequest {
                path: path.into(),
                body,
                principal: owner.clone(),
                method: "POST".into(),
            },
            clock(),
        )
    };
    let reserve = || {
        operation(
            "internal-admission",
            json!({"email":"creator@example.test","command":submission.command,"digest":submission.digest}),
        )
    };
    let approval = reserve()?;
    let plan: Admission = serde_json::from_value(approval[0].clone()).unwrap();
    let admitted = repo
        .invitation(&issue.id, Purpose::CreationInvitation)?
        .unwrap();
    assert!(
        admin
            .execute(
                Command::Act(Change {
                    id: issue.id.clone(),
                    request_id: "revoke".into(),
                    revision: admitted.revision,
                    action: Action::Revoke
                }),
                &vault
            )
            .is_err()
    );
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
    db.execute_batch(SCHEMA).unwrap();
    db.execute_batch("CREATE TRIGGER fail_last BEFORE INSERT ON provisioning_receipts BEGIN SELECT raise(ABORT,'disk failure'); END;").unwrap();
    let send = |db: &mut Connection| -> Result<Value> {
        let tx = db.transaction().unwrap();
        let local = Store::for_setup(Native(&tx), &school)?;
        let req = SchoolRequest {
            school: school.clone(),
            principal: owner.clone(),
            kind: None,
            actor: None,
            year: None,
            policy: Some(serde_json::from_value(approval[1].clone()).unwrap()),
            method: "POST".into(),
            path: "internal-provision".into(),
            body: json!([plan, submission]),
        };
        let result = api::setup(&local, req, Some("fixture-key"), true, clock)?;
        tx.commit().unwrap();
        Ok(result)
    };
    assert_eq!(send(&mut db), Err(Error::Storage));
    let count = |db: &Connection, table: &str| {
        db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| {
            r.get::<_, i64>(0)
        })
        .unwrap()
    };
    for table in [
        "school",
        "years",
        "subjects",
        "permission_assignments",
        "profile_invitations",
    ] {
        assert_eq!(count(&db, table), 0)
    }
    db.execute_batch("DROP TRIGGER fail_last").unwrap();
    let mut original = send(&mut db)?;
    assert!(repo.tenant(&school)?.is_none());
    assert_eq!(reserve()?, approval);
    let retried = send(&mut db)?;
    original["result"]["replayed"] = json!(true);
    assert_eq!(original, retried);
    for (table, n) in [
        ("school", 1),
        ("staff_members", 2),
        ("classes", 2),
        ("academic_periods", 1),
        ("subject_matters", 98),
        ("class_subject_matters", 196),
        ("report_modules", 3),
        ("grade_scales", 1),
        ("permission_assignments", 11),
        ("profile_invitations", 1),
        ("provisioning_receipts", 1),
    ] {
        assert_eq!(count(&db, table), n, "{table}")
    }
    let publish = || operation("internal-publish-school", json!([plan, retried]));
    assert_eq!(publish()?, publish()?);
    assert!(repo.tenant(&school)?.unwrap().onboarding_completed);
    assert!(repo.reservation(None, Some(&school))?.is_none());
    assert_eq!(count(&platform, "integrations"), 1);
    platform
        .execute(
            "UPDATE tenants SET doc=json_set(doc,'$.policy.active',json('false')) WHERE id=?",
            [school.as_str()],
        )
        .unwrap();
    assert_eq!(reserve(), Err(Error::Suspended));
    Ok(())
}
fn teacher_request(db: &mut Connection, method: &str, path: &str, body: Value) -> Result<Value> {
    let tx = db.transaction().unwrap();
    let school = SchoolId::new("eden")?;
    let store = Store::open(Native(&tx), &school)?;
    let req = SchoolRequest {
        policy: None,
        school,
        method: method.into(),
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
        body,
    };
    let result = dispatch(&store, req, "2026-09-01T08:30:00Z".parse().unwrap())?;
    tx.commit().unwrap();
    Ok(result)
}

#[test]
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
    let link = |db: &mut Connection| {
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

#[test]
fn teacher_pages_bind_teacher_offering_and_view_and_break_time_ties() {
    let mut db = school();
    for index in 0..33 {
        db.execute("INSERT INTO lessons(doc) SELECT json_set(doc,'$.id',?1,'$.sessionNote',?2) FROM lessons WHERE id='lesson-1'",[format!("repeat-{index:02}"),if index==0{"\u{feff}".to_string()}else{"done".into()}]).unwrap();
    }
    let get = |db: &mut Connection, q: Value| teacher_request(db, "GET", "teacher/logbook", q);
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

#[test]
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
#[test]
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

#[test]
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
fn record_incident(db: &mut Connection, id: &str) -> Value {
    teacher_request(db,"POST","commands/record-incident",json!({"id":id,"schoolId":"eden","classGroupId":"a","lessonSessionId":"lesson-1","title":"Incident","description":"Details","date":"2026-11-10T09:15:00Z","kind":"major_infraction"})).unwrap()
}
#[test]
fn incident_cursor_scopes_the_author_and_class_and_breaks_date_ties() {
    let mut db = school();
    for i in 0..31 {
        record_incident(&mut db, &format!("case-{i:02}"));
    }
    db.execute("INSERT INTO incidents(doc) SELECT json_set(doc,'$.id','case-99','$.reporterId','staff-id') FROM incidents WHERE id='case-00'",[]).unwrap();
    let get = |db: &mut Connection, q: Value| teacher_request(db, "GET", "teacher/incidents", q);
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
#[test]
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
fn marks_db() -> Connection {
    let mut db = school();
    enroll(&mut db);
    for permission in [
        "GRADE_VALIDATE",
        "GRADE_MANAGE",
        "GRADE_READ",
        "ASSESSMENT_MANAGE",
    ] {
        let grant = json!({"permission":permission,"source":"manual","scopes":[{"kind":"school"}]});
        db.execute(
            "UPDATE profiles SET doc=json_insert(doc,'$.grants[#]',json(?)) WHERE actor='staff-id'",
            [grant.to_string()],
        )
        .unwrap();
    }
    post(&mut db,"commands/manage-student-subject-enrollments",json!({"requestId":"choose","expectedRevisions":{"literature-a":0},"operations":[{"studentClassEnrollmentId":"e1","classSubjectId":"literature-a","selection":{"scope":"annual"}}]})).unwrap();
    teacher_request(&mut db,"POST","commands/create-assessment",json!({"id":"quiz","title":"Quiz","classGroupId":"a","classSubjectId":"literature-a","periodId":"p1","lessonSessionId":"lesson-1","kind":"quiz","maxScore":20})).unwrap();
    db
}
fn write_scores() -> Value {
    json!({"requestId":"batch","assessmentId":"quiz","expectedRevision":0,"results":[{"id":"first","studentId":"s1","score":14}]})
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
fn grade_page(db: &mut Connection) -> Result<bool> {
    let tx = db.transaction().unwrap();
    let repo = Store::open(Native(&tx), &SchoolId::new("eden")?)?;
    let result =
        edaya_application::grading::advance(&repo, "2026-12-12T09:30:00Z".parse().unwrap())?;
    tx.commit().unwrap();
    Ok(result)
}
fn run_grading(db: &mut Connection) {
    for _ in 0..15 {
        if !grade_page(db).unwrap() {
            return;
        }
    }
    panic!("pending grading work")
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
fn certificate(db: &mut Connection) -> Result<Value> {
    post(
        db,
        "commands/request-document-issuance",
        json!({"id":"cert","requestId":"one","sourceId":"e1","templateKey":"schooling-certificate.v1"}),
    )
}
#[test]
fn report_modules_can_be_read_back_by_id_and_grade() {
    let mut db = school();
    let module = json!({"id":"m1","schoolId":"eden","gradeLevelId":"g0","academicYearId":"y1",
                        "name":"Sciences","shortName":"Sci","order":1,
                        "weightingMode":"subject_coefficients","createdAt":"2026-09-01T00:00:00.000Z"});
    db.execute(
        "INSERT INTO report_modules(doc) VALUES(?)",
        [module.to_string()],
    )
    .unwrap();
    assert_eq!(
        request(&mut db, "GET", "entities/report-modules/m1", json!({})).unwrap(),
        module
    );
    assert_eq!(
        post(&mut db, "entities/report-modules/one", json!({"id":"m1"})).unwrap(),
        module
    );
    assert_eq!(
        post(
            &mut db,
            "entities/report-modules/count",
            json!({"gradeLevelId":"g0"})
        )
        .unwrap(),
        json!({"count":1})
    );
    assert_eq!(
        post(
            &mut db,
            "entities/report-modules/list",
            json!({"gradeLevelId":"g0"})
        )
        .unwrap(),
        json!([module])
    );
    assert_eq!(
        post(
            &mut db,
            "entities/report-modules/list",
            json!({"gradeLevelId":"g1"})
        )
        .unwrap(),
        json!([])
    );
}
#[test]
fn document_history_entities_match_the_authorized_query() {
    let mut db = school();
    enroll(&mut db);
    certificate(&mut db).unwrap();
    let query = json!({"studentId":"s1"});
    let history = post(&mut db, "queries/list-document-issuances", query.clone()).unwrap();
    assert_eq!(history[0]["id"], "cert");
    assert_eq!(
        post(&mut db, "entities/document-issuances/one", query.clone()).unwrap(),
        history[0]
    );
    assert_eq!(
        post(&mut db, "entities/document-issuances/count", query.clone()).unwrap(),
        json!({"count":1})
    );
    assert_eq!(
        post(&mut db, "entities/document-issuances/list", query).unwrap(),
        history
    );
    assert_eq!(
        post(
            &mut db,
            "entities/document-issuances/list",
            json!({"studentId":"s2"})
        )
        .unwrap(),
        json!([])
    );
    assert_eq!(
        request(
            &mut db,
            "GET",
            "entities/document-issuances/cert",
            json!({})
        )
        .unwrap(),
        history[0]
    );
}
#[test]
fn numbering_rollback_render_lease_recovery_and_late_acknowledgements() {
    use edaya_application::documents::{Documents, claim, finish};
    let mut db = school();
    enroll(&mut db);
    db.execute_batch("CREATE TRIGGER issue_unavailable BEFORE INSERT ON command_outbox WHEN NEW.event='document.render' BEGIN SELECT RAISE(ABORT,'stop'); END;").unwrap();
    assert_eq!(certificate(&mut db), Err(Error::Storage));
    db.execute_batch("DROP TRIGGER issue_unavailable").unwrap();
    let result = certificate(&mut db).unwrap();
    assert_eq!(result["number"], "SCHOOLIN-2026-2027-000001");
    assert_eq!(certificate(&mut db).unwrap(), result);
    let repo = Store::open(Native(&db), &SchoolId::new("eden").unwrap()).unwrap();
    let now = "2026-09-01T08:31:00Z".parse().unwrap();
    let later = "2026-09-01T08:32:01Z".parse().unwrap();
    let initial = claim(&repo, now).unwrap().unwrap();
    assert!(claim(&repo, now).unwrap().is_none());
    let recovered = claim(&repo, later).unwrap().unwrap();
    assert_ne!(initial.file.storage_key, recovered.file.storage_key);
    let stale = initial.file.storage_key.clone();
    assert!(!finish(&repo, initial, Err("failed"), later).unwrap());
    assert_eq!(
        repo.packet("cert").unwrap().unwrap().projection.status,
        "rendering"
    );
    let mut file = recovered.file.clone();
    file.size_bytes = 238;
    file.checksum = Some("a".repeat(64));
    assert!(finish(&repo, recovered.clone(), Ok(file), later).unwrap());
    assert!(!finish(&repo, recovered, Err("failed"), later).unwrap());
    use edaya_application::files::{Files, due};
    let id = SchoolId::new("eden").unwrap();
    let (key, after) = due(&repo, &id).unwrap().unwrap();
    assert_eq!(key, stale);
    assert!(after > later);
    assert_eq!(
        due(&repo, &SchoolId::new("other").unwrap()),
        Err(Error::Forbidden)
    );
    repo.disposed(&key).unwrap();
    assert!(due(&repo, &id).unwrap().is_none());
    assert_eq!(count_rows(&db, "family_papers WHERE id='cert'"), 1);
    assert_eq!(
        repo.packet("cert").unwrap().unwrap().projection.status,
        "ready"
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM attachments", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
}
#[test]
fn stale_source_during_render_does_not_bind_a_pdf() {
    use edaya_application::documents::{Documents, claim, finish};
    let mut db = school();
    enroll(&mut db);
    certificate(&mut db).unwrap();
    let now = "2026-09-01T08:31:00Z".parse().unwrap();
    let repo = Store::open(Native(&db), &SchoolId::new("eden").unwrap()).unwrap();
    let work = claim(&repo, now).unwrap().unwrap();
    db.execute(
        "UPDATE students SET doc=json_set(doc,'$.firstName','Changed') WHERE id='s1'",
        [],
    )
    .unwrap();
    let mut file = work.file.clone();
    file.size_bytes = 256;
    file.checksum = Some("a".repeat(64));
    assert!(!finish(&repo, work, Ok(file), now).unwrap());
    let failed = repo.packet("cert").unwrap().unwrap().projection;
    assert_eq!(failed.status, "failed");
    assert_eq!(
        failed.failure_code.as_deref(),
        Some("DOCUMENT_SOURCE_CHANGED")
    );
    assert!(failed.artifact_attachment_id.is_none());
    assert_eq!(
        db.query_row("SELECT count(*) FROM attachments", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
}
#[test]
fn document_link_binds_the_principal_scope_storage_key_method_and_expiry() {
    use edaya_application::documents::claim;
    use edaya_http::files::{Effect, Links};
    let mut db = school();
    enroll(&mut db);
    certificate(&mut db).unwrap();
    let now = "2026-09-01T08:31:00Z".parse().unwrap();
    let repo = Store::open(Native(&db), &SchoolId::new("eden").unwrap()).unwrap();
    let work = claim(&repo, now).unwrap().unwrap();
    let req = SchoolRequest {
        policy: None,
        school: SchoolId::new("eden").unwrap(),
        method: "POST".into(),
        path: "/core/queries/grant-document-download".into(),
        principal: Principal {
            subject: SubjectId::new("owner").unwrap(),
            assurance: Assurance::Verified,
            teacher_scope: None,
        },
        kind: Some(Kind::Staff),
        actor: Some(ActorId::new("staff-id").unwrap()),
        year: Some(YearId::new("y1").unwrap()),
        body: json!({}),
    };
    let keys = Links::new(&"a".repeat(32)).unwrap();
    let href = keys
        .grant(
            "https://example.test",
            &req,
            Effect::Download(work.file.clone()),
            now,
        )
        .unwrap();
    let raw = href["downloadUrl"]
        .as_str()
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap();
    let opened = keys.open("GET", raw, now).unwrap();
    assert_eq!(opened.actor, req.actor);
    assert_eq!(opened.kind, req.kind);
    assert_eq!(opened.year, req.year);
    assert_eq!(opened.school, req.school);
    assert_eq!(opened.principal.subject, req.principal.subject);
    assert_eq!(opened.body["key"], work.file.storage_key);
    assert!(keys.open("PUT", raw, now).is_err());
    assert!(
        keys.open("GET", raw, "2026-09-01T08:46:00Z".parse().unwrap())
            .is_err()
    );
    assert!(
        Links::new(&"b".repeat(32))
            .unwrap()
            .open("GET", raw, now)
            .is_err()
    );
}
#[test]
fn staff_note_and_health_grants_are_filtered_before_paging_and_counting() {
    let mut db = school();
    enroll(&mut db);
    db.execute(
        "UPDATE school SET doc=json_set(doc,'$.ownerSubjectId','owner')",
        [],
    )
    .unwrap();
    for (id, student, visibility) in [
        ("1", "s1", "admin_only"),
        ("2", "s2", "staff"),
        ("3", "s1", "staff"),
    ] {
        post(
            &mut db,
            "commands/create-student-note",
            json!({"id":id,"studentId":student,"visibility":visibility,"body":"Memo"}),
        )
        .unwrap();
        post(
            &mut db,
            "commands/upsert-student-health-profile",
            json!({"id":student,"studentId":student,"allergies":"Example"}),
        )
        .unwrap();
    }
    db.execute(
        "UPDATE school SET doc=json_remove(doc,'$.ownerSubjectId')",
        [],
    )
    .unwrap();
    let grants=["STUDENT_READ","STUDENT_NOTE_READ","STUDENT_NOTE_MANAGE","STUDENT_HEALTH_READ","STUDENT_HEALTH_UPDATE"].into_iter().map(|p|json!({"permission":p,"source":"manual","academicYearId":"y1","scopes":[{"kind":"class_group","classGroupId":"a"}]})).collect::<Vec<_>>();
    db.execute(
        "UPDATE profiles SET doc=json_set(doc,'$.grants',json(?)) WHERE kind='staff'",
        [json!(grants).to_string()],
    )
    .unwrap();
    let list = post(&mut db, "entities/student-notes/list", json!({"$limit":1})).unwrap();
    assert_eq!(list[0]["id"], "3");
    assert_eq!(
        post(&mut db, "entities/student-notes/count", json!({})).unwrap(),
        json!({"count":1})
    );
    for id in ["1", "2"] {
        assert_eq!(
            post(
                &mut db,
                "commands/update-student-note",
                json!({"noteId":id,"body":"Edited"})
            ),
            Err(Error::Forbidden)
        );
    }
    assert_eq!(
        post(
            &mut db,
            "commands/upsert-student-health-profile",
            json!({"studentId":"s2"})
        ),
        Err(Error::Forbidden)
    );
    let visible = post(&mut db, "entities/student-health-profiles/list", json!({})).unwrap();
    assert_eq!(visible.as_array().unwrap().len(), 1);
    assert_eq!(visible[0]["studentId"], "s1");
}
#[test]
fn calendar_batch_and_dashboard_event_rollback_together() {
    let mut db = school();
    db.execute(
        "UPDATE school SET doc=json_set(doc,'$.ownerSubjectId','owner')",
        [],
    )
    .unwrap();
    let event = json!({"schoolId":"eden","academicYearId":"y1","id":"event","kind":"holiday","title":"Closed","isNonSchoolDay":true,"startDate":"2026-09-04","endDate":"2026-09-04"});
    let mut invalid = event.clone();
    invalid["id"] = json!("other");
    invalid["scopeKind"] = json!("class_group");
    invalid["scopeId"] = json!("b");
    assert_eq!(
        post(
            &mut db,
            "entities/calendar-events/batch-save",
            json!({"entities":[event,invalid]})
        ),
        Err(Error::Forbidden)
    );
    assert_eq!(
        post(&mut db, "entities/calendar-events/count", json!({})).unwrap(),
        json!({"count":0})
    );
    let dashboard = |db: &mut Connection| {
        post(
            db,
            "queries/get-school-overview",
            json!({"schoolId":"eden","academicYearId":"y1","referenceDate":"2026-09-01"}),
        )
        .unwrap()
    };
    assert_eq!(dashboard(&mut db)["upcoming"], json!([]));
    post(&mut db, "commands/create-calendar-event", event).unwrap();
    let shown = dashboard(&mut db);
    assert_eq!(shown["upcoming"][0]["kind"], "holiday");
    assert_eq!(shown["upcoming"][0]["title"], "Closed");
    assert_eq!(
        post(
            &mut db,
            "entities/calendar-events/batch-delete",
            json!({"ids":["event","unavailable"]})
        ),
        Err(Error::Missing)
    );
    assert_eq!(
        post(&mut db, "entities/calendar-events/count", json!({})).unwrap(),
        json!({"count":1})
    );
}
fn survey() -> Connection {
    let mut db = school();
    db.execute_batch("UPDATE school SET doc=json_set(doc,'$.ownerSubjectId','owner')")
        .unwrap();
    enroll(&mut db);
    choose_subject(&db, "literature-a", "e1");
    post(&mut db,"commands/create-family-feedback-template",json!({"requestId":"f","id":"f","title":"Feedback","allowComment":true,"questions":[{"id":"q","order":1,"label":"Pace"}]})).unwrap();
    post(&mut db,"commands/create-family-feedback-campaign",json!({"requestId":"c","id":"c","title":"Autumn","templateId":"f","academicPeriodId":"p1","academicYearId":"y1","classGroupIds":["a","a"],"opensAt":"2026-09-01T08:30:00Z","closesAt":"2026-09-09T08:30:00Z"})).unwrap();
    db
}
fn survey_tick(db: &Connection, at: &str) -> Option<i64> {
    let repo = Store::open(Native(db), &SchoolId::new("eden").unwrap()).unwrap();
    let now = at.parse().unwrap();
    let next = edaya_application::feedback::advance(&repo, now).unwrap();
    edaya_application::notifications::materialize(&repo, now).unwrap();
    next
}
fn survey_response(db: &Connection) -> Result<Value> {
    family_read(
        db,
        "commands/submit-family-feedback-response",
        json!({"requestId":"answer","campaignId":"c","targetId":"fft:c:lit-a","studentId":"s1","answers":{"q":4},"comment":"confidential"}),
        "y1",
    )
}
fn count_rows(db: &Connection, name: &str) -> u32 {
    db.query_row(&format!("SELECT count(*) FROM {name}"), [], |r| r.get(0))
        .unwrap()
}
#[test]
fn feedback_launch_and_publication_are_atomic_and_moderation_excludes_own_subject() {
    let mut db = survey();
    db.execute_batch("CREATE TRIGGER stop_open BEFORE INSERT ON feedback_slots BEGIN SELECT RAISE(ABORT,'stop'); END;").unwrap();
    let open = "commands/open-family-feedback-campaign";
    let cmd = json!({"requestId":"open","id":"c"});
    assert_eq!(post(&mut db, open, cmd.clone()), Err(Error::Storage));
    assert_eq!(count_rows(&db, "feedback_targets"), 0);
    db.execute_batch("DROP TRIGGER stop_open").unwrap();
    let started = post(&mut db, open, cmd).unwrap();
    assert_eq!(started["eligibleSlotCount"], 1);
    assert_eq!(count_rows(&db, "family_feedback_open"), 1);
    post(
        &mut db,
        "commands/update-family-feedback-template",
        json!({"id":"f","requestId":"disable","allowComment":false}),
    )
    .unwrap();
    let receipt = survey_response(&db).unwrap();
    assert_eq!(receipt["alreadyCompleted"], false);
    assert_eq!(count_rows(&db, "family_feedback_open"), 0);
    assert_eq!(survey_response(&db).unwrap(), receipt);
    assert_eq!(count_rows(&db, "feedback_responses"), 1);
    assert_eq!(
        count_rows(&db, "command_receipts WHERE result LIKE '%confidential%'"),
        0
    );
    db.execute_batch("UPDATE teachers SET doc=json_set(doc,'$.subjectId','owner')")
        .unwrap();
    let comments = "queries/list-family-feedback-comments";
    let target = json!({"campaignId":"c","targetId":"fft:c:lit-a"});
    assert_eq!(
        post(&mut db, comments, target.clone()),
        Err(Error::Forbidden)
    );
    assert_eq!(count_rows(&db, "feedback_comment_audit"), 0);
    db.execute_batch("UPDATE teachers SET doc=json_set(doc,'$.subjectId','t-account'); DELETE FROM guardian_links WHERE student='s1'").unwrap();
    assert_eq!(survey_response(&db), Err(Error::Forbidden));
    let read = post(&mut db, comments, target).unwrap();
    assert_eq!(read["comments"][0]["comment"], "confidential");
    assert!(read["comments"][0].get("studentId").is_none());
    assert_eq!(count_rows(&db, "feedback_comment_audit"), 1);
    post(
        &mut db,
        "commands/close-family-feedback-campaign",
        json!({"id":"c","requestId":"close"}),
    )
    .unwrap();
    db.execute_batch("CREATE TRIGGER stop_publish BEFORE INSERT ON feedback_outbox BEGIN SELECT RAISE(ABORT,'stop'); END;").unwrap();
    let publish = "commands/publish-family-feedback-campaign";
    let cmd = json!({"requestId":"publish","id":"c"});
    assert_eq!(post(&mut db, publish, cmd.clone()), Err(Error::Storage));
    assert_eq!(count_rows(&db, "feedback_snapshots"), 0);
    db.execute_batch("DROP TRIGGER stop_publish").unwrap();
    post(&mut db, publish, cmd).unwrap();
    let review = "queries/get-family-feedback-aggregate-review";
    let before = post(&mut db, review, json!({"campaignId":"c"})).unwrap();
    assert_eq!(before["targets"][0]["overallSuppressed"], true);
    assert!(survey_tick(&db, "2026-12-01T10:00:00Z").is_none());
    assert_eq!(count_rows(&db, "feedback_responses"), 0);
    assert_eq!(
        count_rows(
            &db,
            "feedback_slots WHERE doc->>'$.completingGuardianId' IS NOT NULL"
        ),
        0
    );
    assert_eq!(
        post(&mut db, review, json!({"campaignId":"c"})).unwrap(),
        before
    );
}
#[test]
fn unrelated_school_alarms_do_not_open_a_campaign_before_the_cron_tick() {
    let mut db = survey();
    post(
        &mut db,
        "commands/schedule-family-feedback-campaign",
        json!({"id":"c","requestId":"schedule"}),
    )
    .unwrap();
    db.execute("UPDATE feedback_rounds SET doc=json_set(doc,'$.updatedAt','2026-09-01T08:31:01.000Z') WHERE id='c'", []).unwrap();
    let next: Instant = "2026-09-01T08:35:00Z".parse().unwrap();
    assert_eq!(
        survey_tick(&db, "2026-09-01T08:34:59Z"),
        Some(next.timestamp_millis())
    );
    assert_eq!(
        count_rows(&db, "feedback_rounds WHERE doc->>'$.status'='scheduled'"),
        1
    );
    survey_tick(&db, "2026-09-01T08:35:00Z");
    assert_eq!(
        count_rows(&db, "feedback_rounds WHERE doc->>'$.status'='open'"),
        1
    );
}
#[test]
fn feedback_schedule_deduplicates_due_reminders_and_purges_on_time() {
    let mut db = survey();
    post(
        &mut db,
        "commands/schedule-family-feedback-campaign",
        json!({"id":"c","requestId":"schedule"}),
    )
    .unwrap();
    for (at, next) in [
        ("2026-09-01T08:29:00Z", "2026-09-01T08:30:00Z"),
        ("2026-09-01T08:30:00Z", "2026-09-05T08:30:00Z"),
        ("2026-09-05T08:30:00Z", "2026-09-07T08:30:00Z"),
        ("2026-09-07T08:30:00Z", "2026-09-09T08:30:00Z"),
        ("2026-09-09T08:30:00Z", "2026-11-24T08:30:00Z"),
        ("2026-11-24T08:30:00Z", "2026-12-08T08:30:00Z"),
    ] {
        let expected = Some(next.parse::<Instant>().unwrap().timestamp_millis());
        assert_eq!(survey_tick(&db, at), expected);
        assert_eq!(survey_tick(&db, at), expected);
    }
    assert_eq!(count_rows(&db, "feedback_outbox"), 4);
    assert_eq!(
        count_rows(
            &db,
            "message_deliveries WHERE doc->>'$.eventKey'='family_feedback.reminder' AND kind='guardian' AND doc->>'$.body' LIKE '%1 questionnaire%' AND doc->>'$.sourceKey' IN('family_feedback.reminder:c:mid','family_feedback.reminder:c:final')"
        ),
        2
    );
    assert_eq!(
        count_rows(
            &db,
            "message_deliveries WHERE doc->>'$.eventKey'='family_feedback.purge_reminder' AND kind='staff' AND doc->>'$.sourceKey'='family_feedback.purge_reminder:c' AND doc->>'$.body' LIKE '%8 déc. 2026%'"
        ),
        1
    );
    assert_eq!(count_rows(&db, "family_feedback_open"), 0);
    assert_eq!(survey_tick(&db, "2026-12-08T08:30:00Z"), None);
    assert_eq!(
        count_rows(
            &db,
            "feedback_rounds WHERE doc->>'$.answersPurgedAt' IS NOT NULL"
        ),
        1
    );
}
fn fee_school(automatic: bool) -> Connection {
    let mut db = school();
    db.execute_batch(
        "UPDATE school SET doc=json_set(doc,'$.ownerSubjectId','owner','$.financeCurrency','USD')",
    )
    .unwrap();
    let mut fee = json!({"id":"fee","name":"Supplies","defaultPrice":501,"academicYearId":"y1","currency":"USD","billingTerms":{"kind":"one_time","installments":[{"label":"A","percentage":50,"dueDate":"2026-08-01"},{"label":"B","percentage":50,"dueDate":"2026-12-01"}]},"status":"active"});
    if automatic {
        fee["autoBilling"] =
            json!({"mode":"matching","gradeLevelIds":["g0"],"placementStatusIds":null})
    }
    post(&mut db, "commands/create-catalog-service", fee).unwrap();
    enroll(&mut db);
    if !automatic {
        post(
            &mut db,
            "commands/enroll-students-in-service",
            json!({"id":"fee","catalogServiceId":"fee","studentIds":["s2","s1"]}),
        )
        .unwrap();
    }
    db
}
fn receipt_cmd(id: &str) -> Value {
    json!({"id":id,"method":"cash","amount":400,"studentId":"s1","academicYearId":"y1","paymentDate":"2026-09-01","allocation":{"mode":"fifo"}})
}
#[test]
fn finance_preserves_ledger_and_home_totals_on_rollback_reversal_and_replay() {
    let mut db = fee_school(false);
    db.execute_batch("CREATE TRIGGER stop_receipt BEFORE INSERT ON command_audit WHEN new.action='recordPayment' BEGIN SELECT RAISE(ABORT,'stop'); END;").unwrap();
    let command = "commands/record-payment";
    let pay = receipt_cmd("r");
    assert_eq!(post(&mut db, command, pay.clone()), Err(Error::Storage));
    for table in [
        "fee_entries",
        "fee_payments",
        "fee_accounts",
        "dashboard_receipts",
        "fee_allocations",
    ] {
        assert_eq!(count_rows(&db, table), 0)
    }
    assert_eq!(count_rows(&db, "dashboard_dues"), 4);
    db.execute_batch("DROP TRIGGER stop_receipt").unwrap();
    let paid = post(&mut db, command, pay.clone()).unwrap();
    assert_eq!(post(&mut db, command, pay.clone()).unwrap(), paid);
    assert_eq!(count_rows(&db, "fee_entries"), 2);
    assert_eq!(count_rows(&db, "dashboard_receipts"), 1);
    let summary = "guardian/fees/summary";
    let scope = json!({"academicYearId":"y1","studentId":"s1"});
    let balances = family_read(&db, summary, scope.clone(), "y1").unwrap();
    assert_eq!(balances["outstanding"], 101);
    assert_eq!(balances["overdue"], 0);
    let reversal = "commands/reverse-payment";
    let bad = json!({"paymentId":"r"});
    assert!(matches!(
        post(&mut db, reversal, bad),
        Err(Error::Conflict("PAYMENT_REVERSAL_INSUFFICIENT_FUNDS", _))
    ));
    let id: String = db
        .query_row("SELECT id FROM fee_allocations", [], |r| r.get(0))
        .unwrap();
    let undo = json!({"paymentId":"r","reverseAllocationIds":[id]});
    let row = post(&mut db, reversal, undo.clone()).unwrap();
    assert_eq!(row["status"], "reversed");
    assert_eq!(post(&mut db, reversal, undo).unwrap(), row);
    assert_eq!(count_rows(&db, "fee_entries"), 4);
    assert_eq!(count_rows(&db, "dashboard_receipts"), 0);
    assert_eq!(count_rows(&db, "dashboard_dues"), 4);
    assert_eq!(
        family_read(&db, summary, scope, "y1").unwrap()["overdue"],
        251
    );
    db.execute_batch("UPDATE school SET doc=json_remove(doc,'$.ownerSubjectId')")
        .unwrap();
    assert_eq!(post(&mut db, command, pay), Err(Error::Forbidden))
}
#[test]
fn finance_rejects_duplicate_targets_and_other_students_allocations() {
    let mut db = fee_school(false);
    let mut pay = receipt_cmd("r");
    pay["amount"] = json!(1000);
    pay["allocation"] = json!({"mode":"targeted","targets":[{"chargeId":"fee:s1","amount":300},{"chargeId":"fee:s1","amount":202}]});
    assert!(matches!(
        post(&mut db, "commands/record-payment", pay.clone()),
        Err(Error::Conflict("ALLOCATION_EXCEEDS_CHARGE", _))
    ));
    assert_eq!(count_rows(&db, "fee_accounts"), 0);
    pay["allocation"] = json!({"mode":"targeted","targets":[{"chargeId":"fee:s2","amount":100}]});
    assert!(matches!(
        post(&mut db, "commands/record-payment", pay),
        Err(Error::Conflict("CHARGE_STUDENT_MISMATCH", _))
    ));
    assert_eq!(count_rows(&db, "fee_accounts"), 0);
    let pay = receipt_cmd("r");
    post(&mut db, "commands/record-payment", pay.clone()).unwrap();
    let other = json!({"studentId":"s2","id":"other","academicYearId":"y1","method":"cash","paymentDate":"2026-08-01","amount":100});
    post(&mut db, "commands/record-payment", other).unwrap();
    let id: String = db
        .query_row("SELECT id FROM fee_allocations", [], |r| r.get(0))
        .unwrap();
    let undo = json!({"paymentId":"other","reverseAllocationIds":[id]});
    assert_eq!(
        post(&mut db, "commands/reverse-payment", undo),
        Err(Error::Forbidden)
    );
    assert_eq!(count_rows(&db, "fee_entries"), 3);
    db.execute_batch("UPDATE school SET doc=json_remove(doc,'$.ownerSubjectId');UPDATE profiles SET doc=json_set(doc,'$.grants',json('[{\"permission\":\"PAYMENT_READ\",\"source\":\"manual\",\"academicYearId\":\"y1\",\"scopes\":[{\"kind\":\"class_group\",\"classGroupId\":\"a\"}]}]')) WHERE kind='staff'").unwrap();
    let scoped = post(
        &mut db,
        "queries/get-finance-billing-page",
        json!({"schoolId":"eden","academicYearId":"y1"}),
    )
    .unwrap();
    assert_eq!(scoped["total"], 1);
    assert_eq!(scoped["rows"][0]["studentId"], "s1");
    assert_eq!(
        post(
            &mut db,
            "queries/get-student-finance-summary",
            json!({"studentId":"s2","academicYearId":"y1"})
        ),
        Err(Error::Forbidden)
    );
}
fn billing_tick(db: &mut Connection) -> Result<bool> {
    let tx = db.transaction().unwrap();
    let repo = Store::open(Native(&tx), &SchoolId::new("eden")?)?;
    let more = edaya_application::finance::advance(&repo, "2026-09-01T08:31:00Z".parse().unwrap())?;
    tx.commit().unwrap();
    Ok(more)
}
#[test]
fn finance_automatic_billing_recovers_and_skips_duplicate_candidates() {
    use edaya_application::finance::{self, Finance};
    let mut db = fee_school(true);
    assert_eq!(count_rows(&db, "fee_runs"), 2);
    db.execute_batch("CREATE TRIGGER stop_fee BEFORE INSERT ON fee_charges BEGIN SELECT RAISE(ABORT,'stop');END;").unwrap();
    assert_eq!(billing_tick(&mut db), Err(Error::Storage));
    assert_eq!(count_rows(&db, "fee_enrollments"), 0);
    db.execute_batch("DROP TRIGGER stop_fee").unwrap();
    let repo = Store::open(Native(&db), &SchoolId::new("eden").unwrap()).unwrap();
    let run = repo.next_run().unwrap().unwrap();
    finance::mark_failed(&repo, &run.id, "2026-09-01T08:31:00Z".parse().unwrap()).unwrap();
    let retry = json!({"requestId":"retry","runId":run.id});
    let path = "commands/retry-auto-billing";
    let accepted = post(&mut db, path, retry.clone()).unwrap();
    assert_eq!(accepted["id"], run.id);
    assert!(billing_tick(&mut db).unwrap());
    assert!(!billing_tick(&mut db).unwrap());
    assert_eq!(post(&mut db, path, retry).unwrap(), accepted);
    assert_eq!(count_rows(&db, "fee_charges"), 1);
    assert_eq!(
        count_rows(&db, "fee_enrollments WHERE doc->>'$.source'='automatic'"),
        1
    );
    assert_eq!(
        count_rows(&db, "fee_runs WHERE doc->>'$.skippedCount'=1"),
        1
    );
    assert_eq!(
        count_rows(&db, "fee_runs WHERE doc->>'$.status'='completed'"),
        2
    );
}
#[test]
fn placement_status_change_and_automatic_fee_are_atomic_and_idempotent() {
    let mut db = school();
    db.execute_batch(
        "UPDATE school SET doc=json_set(doc,'$.ownerSubjectId','owner','$.financeCurrency','USD')",
    )
    .unwrap();
    post(
        &mut db,
        "commands/configure-placement-status",
        json!({"id":"resident","name":"Resident"}),
    )
    .unwrap();
    let fee = json!({"id":"boarding","name":"Meals","academicYearId":"y1","status":"active","defaultPrice":500,"currency":"USD","billingTerms":{"kind":"one_time","installments":[{"label":"Meals","percentage":100,"dueDate":"2026-09-01"}]},"autoBilling":{"mode":"matching","placementStatusIds":["resident"]}});
    post(&mut db, "commands/create-catalog-service", fee).unwrap();
    enroll(&mut db);
    while billing_tick(&mut db).unwrap() {}
    assert_eq!(count_rows(&db, "fee_charges"), 0);
    let edit = "commands/upsert-student-academic-year-profile";
    let data = json!({"studentId":"s1","academicYearId":"y1","placementStatusId":"resident"});
    db.execute_batch(
        "CREATE TRIGGER fail_run BEFORE INSERT ON fee_runs BEGIN SELECT RAISE(ABORT,'stop');END;",
    )
    .unwrap();
    assert_eq!(post(&mut db, edit, data.clone()), Err(Error::Storage));
    assert_eq!(count_rows(&db, "student_annual_profiles"), 0);
    db.execute_batch("DROP TRIGGER fail_run").unwrap();
    let row = post(&mut db, edit, data.clone()).unwrap();
    assert_eq!(post(&mut db, edit, data).unwrap()["id"], row["id"]);
    assert_eq!(
        count_rows(
            &db,
            "fee_runs WHERE doc->>'$.trigger'='placement_status_changed'"
        ),
        1
    );
    assert!(!billing_tick(&mut db).unwrap());
    assert_eq!(count_rows(&db, "fee_charges"), 1);
    post(
        &mut db,
        "commands/remove-student-academic-year-profile",
        json!({"id":row["id"]}),
    )
    .unwrap();
    assert!(matches!(
        post(
            &mut db,
            "entities/placement-statuses/delete",
            json!({"id":"resident"})
        ),
        Err(Error::Conflict("PLACEMENT_STATUS_IN_USE", _))
    ));
    assert!(!billing_tick(&mut db).unwrap());
    assert_eq!(count_rows(&db, "fee_charges"), 1);
}
#[test]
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
#[test]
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
fn curriculum_school() -> Connection {
    let mut db = school();
    db.execute_batch("UPDATE school SET doc=json_set(doc,'$.ownerSubjectId','owner')")
        .unwrap();
    post(
        &mut db,
        "commands/configure-subject-category",
        json!({"id":"languages","name":"Languages"}),
    )
    .unwrap();
    enroll(&mut db);
    db
}
fn language_course() -> Value {
    json!({"id":"french","academicYearId":"y1","gradeLevelId":"g0","name":"French","categoryId":"languages","classSubjectIdsByClassGroupId":{"a":"french-a"}})
}
#[test]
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
#[test]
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
#[test]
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
#[test]
fn announcement_delivery_rolls_back_and_deduplicates_audiences_by_profile() {
    let mut db = curriculum_school();
    post(
        &mut db,
        "commands/create-announcement",
        json!({"id":"école:open","schoolId":"eden","title":"School","content":"Opens tomorrow"}),
    )
    .unwrap();
    for (id, kind, target) in [
        ("t1", "class_group", Some("a")),
        ("t2", "grade_level", Some("g0")),
        ("t3", "staff_member", Some("staff-id")),
        ("t4", "all_guardians", None),
    ] {
        post(
            &mut db,
            "commands/add-target",
            json!({"id":id,"announcementId":"école:open","targetKind":kind,"targetId":target}),
        )
        .unwrap();
    }
    let publish = "commands/publish-announcement";
    let cmd = json!({"announcementId":"école:open"});
    db.execute_batch("CREATE TRIGGER disrupt BEFORE INSERT ON notification_outbox WHEN new.delivery LIKE '%:teacher:%' BEGIN SELECT RAISE(ABORT,'stop');END;").unwrap();
    assert_eq!(post(&mut db, publish, cmd.clone()), Err(Error::Storage));
    assert_eq!(
        count_rows(&db, "announcements WHERE doc->>'$.status'='draft'"),
        1
    );
    assert_eq!(count_rows(&db, "message_deliveries"), 0);
    assert_eq!(count_rows(&db, "notification_outbox"), 0);
    db.execute_batch("DROP TRIGGER disrupt").unwrap();
    let published = post(&mut db, publish, cmd.clone()).unwrap();
    assert_eq!(post(&mut db, publish, cmd).unwrap(), published);
    assert_eq!(count_rows(&db, "notification_outbox"), 3);
    assert_eq!(
        count_rows(&db, "message_deliveries WHERE subject='owner'"),
        2
    );
    assert_eq!(
        count_rows(
            &db,
            "message_deliveries WHERE id='delivery:v2:eden:%C3%A9cole%3Aopen:owner:guardian:guardian-id'"
        ),
        1
    );
    assert_eq!(
        count_rows(&db, "message_deliveries WHERE kind='teacher'"),
        1
    );
}
#[test]
fn announcements_check_all_targets_before_granting_class_publication() {
    let mut db = curriculum_school();
    post(
        &mut db,
        "commands/create-announcement",
        json!({"id":"n","schoolId":"eden","title":"News","content":"Semester"}),
    )
    .unwrap();
    post(
        &mut db,
        "commands/add-target",
        json!({"id":"t1","announcementId":"n","targetKind":"class_group","targetId":"a"}),
    )
    .unwrap();
    post(
        &mut db,
        "commands/add-target",
        json!({"id":"t2","announcementId":"n","targetKind":"school"}),
    )
    .unwrap();
    db.execute_batch(r#"UPDATE school SET doc=json_remove(doc,'$.ownerSubjectId');UPDATE profiles SET doc=json_set(doc,'$.grants',json('[{"permission":"COMMUNICATION_SEND","source":"manual","academicYearId":"y1","scopes":[{"kind":"class_group","classGroupId":"a"}]},{"permission":"COMMUNICATION_DRAFT_MANAGE","source":"manual","scopes":[{"kind":"school"}]}]')) WHERE kind='staff'"#).unwrap();
    let publish = "commands/publish-announcement";
    let cmd = json!({"announcementId":"n"});
    assert_eq!(post(&mut db, publish, cmd.clone()), Err(Error::Forbidden));
    assert_eq!(count_rows(&db, "message_deliveries"), 0);
    post(
        &mut db,
        "commands/remove-announcement-target",
        json!({"announcementTargetId":"t2"}),
    )
    .unwrap();
    post(&mut db, publish, cmd).unwrap();
    assert_eq!(
        count_rows(&db, "message_deliveries WHERE kind='guardian'"),
        1
    );
    assert_eq!(
        count_rows(&db, "message_deliveries WHERE kind='teacher'"),
        1
    );
    assert_eq!(count_rows(&db, "message_deliveries WHERE kind='staff'"), 0);
}
#[test]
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

#[test]
fn resolved_grants_change_with_status_dates_and_revocation_on_the_next_request() {
    let mut db = school();
    let mut cmd = json!({"id":"roster","schoolId":"eden","staffId":"staff-id","academicYearId":"y1","permission":"GRADE_READ","customScopes":[{"kind":"class_group","classGroupId":"a"}]});
    db.execute("UPDATE profiles SET doc=json_set(doc,'$.grants',json(?)) WHERE kind='staff'",[json!([
        {"permission":"ACCESS_CONTROL_MANAGE","scopes":[{"kind":"school"}],"source":"manual"},
        {"permission":"GRADE_READ","scopes":[{"kind":"all","grain":"grade_level"}],"source":"manual"}]).to_string()]).unwrap();
    let check = |db: &mut Connection, expected: usize| {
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
#[path = "sqlite/imports.rs"]
mod imports_tests;
#[test]
fn receipt_frozen_before_reversal_cannot_be_published_afterwards() {
    use edaya_application::documents::{Documents, claim, finish};
    let mut db = fee_school(false);
    post(&mut db, "commands/record-payment", receipt_cmd("cash")).unwrap();
    let command =
        json!({"id":"paper","requestId":"one","sourceId":"cash","templateKey":"receipt.v1"});
    post(
        &mut db,
        "commands/request-document-issuance",
        command.clone(),
    )
    .unwrap();
    let now = "2026-09-01T08:31:00Z".parse().unwrap();
    let school = SchoolId::new("eden").unwrap();
    let work = claim(&Store::open(Native(&db), &school).unwrap(), now)
        .unwrap()
        .unwrap();
    let id: String = db
        .query_row("SELECT id FROM fee_allocations", [], |r| r.get(0))
        .unwrap();
    post(
        &mut db,
        "commands/reverse-payment",
        json!({"paymentId":"cash","reverseAllocationIds":[id]}),
    )
    .unwrap();
    let repo = Store::open(Native(&db), &school).unwrap();
    let mut file = work.file.clone();
    file.size_bytes = 256;
    file.checksum = Some("a".repeat(64));
    assert!(!finish(&repo, work, Ok(file), now).unwrap());
    let failed = repo.packet("paper").unwrap().unwrap();
    assert_eq!(failed.facts.finance.unwrap().payment, Some(400));
    assert_eq!(
        failed.projection.failure_code.as_deref(),
        Some("DOCUMENT_SOURCE_CHANGED")
    );
    assert!(failed.projection.artifact_attachment_id.is_none());
    let replay = post(&mut db, "commands/request-document-issuance", command).unwrap();
    assert_eq!(replay["status"], "failed");
}
#[test]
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
mod dispatch_checks {
    use super::*;
    use edaya_application::{
        delivery::{Deliveries, InspectionStore},
        dispatch::{Queue, finish, reserve},
    };
    use edaya_domain::dispatch::{Acknowledgment, Contacts};
    fn contacts() -> Contacts {
        let fixture: Value = serde_json::from_str(include_str!("platform.json")).unwrap();
        let settings: platform::SystemSettings =
            serde_json::from_value(fixture["settings"].clone()).unwrap();
        let mut school: platform::Tenant =
            serde_json::from_value(fixture["schools"][0].clone()).unwrap();
        school.policy.notifications = None;
        Contacts {
            policy: school.effective(&settings),
            preferences: None,
            primary: messaging::Primary {
                email: Some("first@example.test".into()),
                ..Default::default()
            },
        }
    }
    fn queued() -> Connection {
        let mut db = school();
        enroll(&mut db);
        let mut call = submission();
        call["entries"][0]["status"] = json!("absent");
        post(&mut db, SUBMIT, call).unwrap();
        db
    }
    fn at() -> Instant {
        "2026-09-02T20:00:00Z".parse().unwrap()
    }
    #[test]
    fn claimed_once_and_late_result_cannot_overwrite_newer_attempt_or_read_receipt() -> Result<()> {
        let db = queued();
        let repo = Store::open(Native(&db), &SchoolId::new("eden")?)?;
        let next = || repo.next_delivery().unwrap().unwrap();
        let stale = next();
        let first = reserve(&repo, next(), contacts(), at())?.unwrap();
        assert_eq!(first.destination, "first@example.test");
        assert!(reserve(&repo, stale, contacts(), at())?.is_none());
        assert!(finish(&repo, &first, Acknowledgment::Retry, at())?);
        assert!(reserve(&repo, next(), contacts(), at())?.is_none());
        let later = at() + chrono::Duration::seconds(11);
        let mut updated = contacts();
        updated.preferences = Some(messaging::Settings {
            email_source: messaging::Source::Custom,
            custom_email: Some("new@example.test".into()),
            ..Default::default()
        });
        let second = reserve(&repo, next(), updated, later)?.unwrap();
        assert_eq!(second.destination, "new@example.test");
        assert_eq!(second.idempotency_key, first.idempotency_key);
        assert_ne!(second.attempt_id, first.attempt_id);
        assert!(!finish(&repo, &first, Acknowledgment::Rejected, later)?);
        let mut msg = repo.delivery(&first.delivery_id)?.unwrap().message;
        assert!(msg.mark_read(later));
        repo.update_delivery(&msg)?;
        assert!(finish(
            &repo,
            &second,
            Acknowledgment::Delivered {
                provider_message_id: "record".into()
            },
            later
        )?);
        assert!(!finish(&repo, &second, Acknowledgment::Uncertain, later)?);
        assert!(repo.next_delivery()?.is_none());
        let row = repo.delivery(&second.delivery_id)?.unwrap();
        assert_eq!(row.message.summary.status, delivery::Status::Read);
        assert_eq!(
            row.outcomes()[0].confirmation,
            delivery::Confirmation::ConfirmedDelivered
        );
        assert_eq!(row.trail.unwrap().channels[0].attempts.len(), 2);
        Ok(())
    }
    #[test]
    fn after_interrupted_send_expiry_stops_automatic_resending() -> Result<()> {
        let db = queued();
        let repo = Store::open(Native(&db), &SchoolId::new("eden")?)?;
        let first = reserve(&repo, repo.next_delivery()?.unwrap(), contacts(), at())?.unwrap();
        let later = at() + chrono::Duration::seconds(62);
        assert!(reserve(&repo, repo.next_delivery()?.unwrap(), contacts(), later)?.is_none());
        assert!(repo.next_delivery()?.is_none());
        assert!(!finish(&repo, &first, Acknowledgment::Rejected, later)?);
        let row = repo.delivery(&first.delivery_id)?.unwrap();
        assert_eq!(
            row.message.summary.failure_reason.as_deref(),
            Some("DELIVERY_UNCERTAIN")
        );
        assert_eq!(
            row.outcomes()[0].confirmation,
            delivery::Confirmation::Uncertain
        );
        Ok(())
    }
    #[test]
    fn no_provider_call_after_access_or_preference_change() -> Result<()> {
        for revoke in [
            "UPDATE guardian_links SET doc=json_set(doc,'$.receivesAttendanceAlerts',json('false'))",
            "DELETE FROM guardian_links",
            "UPDATE guardians SET doc=json_set(doc,'$.hasAccess',json('false'))",
            "UPDATE notification_settings SET doc=json_set(doc,'$.attendanceRecorded.enable_email',json('false'))",
        ] {
            let db = queued();
            let repo = Store::open(Native(&db), &SchoolId::new("eden")?)?;
            let item = repo.next_delivery()?.unwrap();
            db.execute_batch(revoke).unwrap();
            assert!(reserve(&repo, item, contacts(), at())?.is_none());
            assert!(repo.next_delivery()?.is_none());
        }
        Ok(())
    }
}
#[test]
fn school_projection_survives_stale_ack_replay_and_retention() -> Result<()> {
    use edaya_application::{
        delivery::{Deliveries, InspectionStore},
        projection::{SchoolChanges, ingest},
    };
    use edaya_sqlite::platform::PlatformStore;
    let mut db = school();
    enroll(&mut db);
    let mut call = submission();
    call["entries"][0]["status"] = json!("absent");
    post(&mut db, SUBMIT, call)?;
    let school = SchoolId::new("eden")?;
    let r = Store::open(Native(&db), &school)?;
    let admin = platform_db();
    let platform = PlatformStore::new(Native(&admin));
    let at: Instant = "2026-09-02T12:00:00Z".parse().unwrap();
    assert!(r.seen(at)?);
    assert!(!r.seen(at)?);
    let first = r.changes(&school)?.unwrap();
    let seq = first.through;
    let stale = r.changes(&school)?.unwrap();
    let mut msg = r.messages(&school, None)?.pop().unwrap();
    msg.mark_read(at);
    r.update_delivery(&msg)?;
    ingest(&platform, first, at)?;
    r.acknowledge(seq)?;
    assert_ne!(
        platform
            .delivery(&msg.summary.id)?
            .unwrap()
            .message
            .summary
            .status,
        delivery::Status::Read
    );
    let changes = r.changes(&school)?.unwrap();
    let seq = changes.through;
    ingest(&platform, changes, at)?;
    r.acknowledge(seq)?;
    ingest(&platform, stale, at)?;
    assert!(r.changes(&school)?.is_none());
    assert_eq!(
        platform
            .delivery(&msg.summary.id)?
            .unwrap()
            .message
            .summary
            .status,
        delivery::Status::Read
    );
    assert_eq!(count_rows(&admin, "delivery_summary"), 1);
    assert_eq!(count_rows(&admin, "daily_usage"), 1);
    db.execute_batch("UPDATE notification_outbox SET status='sent'")
        .unwrap();
    assert!(!r.expire_details(at)?);
    ingest(&platform, r.changes(&school)?.unwrap(), at)?;
    let copy = platform.delivery(&msg.summary.id)?.unwrap();
    assert!(copy.trail.is_none());
    assert_eq!(copy.message.summary.status, delivery::Status::Read);
    assert_eq!(
        count_rows(&admin, "delivery_summary WHERE summary_only=1"),
        1
    );
    Ok(())
}
#[test]
fn clean_platform_bootstrap_is_explicit_once_and_preserves_revocation() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(edaya_sqlite::platform::SCHEMA).unwrap();
    let time: Instant = "2026-10-31T08:00:00Z".parse().unwrap();
    let setup = |value| edaya_sqlite::platform::bootstrap(&Native(&db), value, time);
    setup(None).unwrap();
    let settings = |user| platform_call(&db, user, "settings/get", json!({}));
    assert_eq!(settings("admin"), Err(Error::Unauthorized));
    assert_eq!(
        setup(Some(
            r#"{"email":"admin@example.test","subjectId":"root","permissions":[]}"#
        )),
        Err(Error::Storage)
    );
    let binding = Some(r#"{"email":"Admin@Example.Test","subjectId":"root"}"#);
    setup(binding).unwrap();
    let initial = settings("root").unwrap();
    assert_eq!(initial["profilePhotoMaxBytes"], 1048576);
    assert_eq!(initial["revision"], 1);
    assert_eq!(initial["accountInvitationTtlDays"], 7);
    assert_eq!(
        platform_call(&db, "root", "metrics/get", json!({})).unwrap()["schools"],
        0
    );
    db.execute_batch("UPDATE system_settings SET doc=json_set(doc,'$.revision',5); UPDATE operators SET doc=json_set(doc,'$.isActive',json('false'))").unwrap();
    setup(binding).unwrap();
    setup(Some(
        r#"{"email":"other@example.test","subjectId":"second"}"#,
    ))
    .unwrap();
    assert_eq!(settings("root"), Err(Error::Unauthorized));
    assert_eq!(settings("second"), Err(Error::Unauthorized));
    assert_eq!(
        db.query_row(
            "SELECT doc->>'$.revision' FROM system_settings",
            [],
            |row| row.get::<_, i64>(0)
        )
        .unwrap(),
        5
    );
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM platform_audit WHERE actor='bootstrap'",
            [],
            |row| row.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
}

#[test]
fn notification_projection_drains_more_than_one_transaction_page() {
    let mut db = school();
    enroll(&mut db);
    post(&mut db, SUBMIT, submission()).unwrap();
    let tx = db.transaction().unwrap();
    tx.execute_batch("WITH RECURSIVE counter(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM counter WHERE i<130)
         INSERT INTO command_receipts(scope,digest,result) SELECT 'test:'||i,'digest','{}' FROM counter;
         INSERT INTO command_outbox(scope,event,resource) SELECT scope,'attendance.recorded','daily:a:2026-09-02'
         FROM command_receipts WHERE scope LIKE 'test:%';").unwrap();
    let repo = Store::open(Native(&tx), &SchoolId::new("eden").unwrap()).unwrap();
    edaya_application::notifications::materialize(&repo, "2026-09-02T11:30:00Z".parse().unwrap())
        .unwrap();
    assert_eq!(tx.query_row("SELECT count(*) FROM command_outbox WHERE scope LIKE 'test:%' AND processed_at IS NOT NULL",[],|row|row.get::<_,i64>(0)).unwrap(),130);
}
#[test]
fn language_replication_respects_versions_later_memberships_and_unset() -> Result<()> {
    use edaya_application::communications::Communications;
    use edaya_application::projection::{LanguageQueue, language};
    use edaya_domain::{communications::Locale, projection::LanguageChange};
    use edaya_sqlite::platform::PlatformStore;
    let admin = platform_db();
    let platform = PlatformStore::new(Native(&admin));
    let account = SubjectId::new("new-family")?;
    let change = |locale, version| LanguageChange {
        account_id: account.clone(),
        locale,
        version,
    };
    assert_eq!(
        language(
            &platform,
            &SubjectId::new("different")?,
            change(Some(Locale::Fr), 1)
        ),
        Err(Error::Forbidden)
    );
    language(&platform, &account, change(Some(Locale::Fr), 1))?;
    assert!(platform.pending_language()?.is_none());
    admin
        .execute(
            "INSERT INTO membership_index(subject,school) VALUES('new-family','eden')",
            [],
        )
        .unwrap();
    let (eden, stale) = platform.pending_language()?.unwrap();
    language(&platform, &account, change(Some(Locale::En), 2))?;
    platform.acknowledged_language(&eden, &stale)?;
    let (id, fresh) = platform.pending_language()?.unwrap();
    assert_eq!(fresh.version, 2);
    let db = school();
    let repo = Store::open(Native(&db), &id)?;
    language(&repo, &account, fresh)?;
    language(&repo, &account, stale)?;
    assert!(matches!(repo.preferred_locale(&account)?, Some(Locale::En)));
    language(&platform, &account, change(None, 3))?;
    let (id, reset) = platform.pending_language()?.unwrap();
    platform.acknowledged_language(&id, &reset)?;
    language(&repo, &account, reset)?;
    assert!(repo.preferred_locale(&account)?.is_none());
    assert!(platform.pending_language()?.is_none());
    Ok(())
}

#[test]
fn one_attendance_call_can_have_two_locales_and_only_one_delivery_each() -> Result<()> {
    let mut db = school();
    enroll(&mut db);
    db.execute_batch("INSERT INTO guardians(doc) SELECT json_set(doc,'$.id','extra','$.subjectId','second-account') FROM guardians WHERE id='guardian-id';
        INSERT INTO account_languages VALUES('second-account','en',1);").unwrap();
    post(
        &mut db,
        "commands/link-guardian-to-student",
        json!({"guardianId":"extra","studentId":"s1","id":"second-link"}),
    )?;
    let mut call = submission();
    call["entries"][0]["status"] = json!("late");
    post(&mut db, SUBMIT, call.clone())?;
    post(&mut db, SUBMIT, call)?;
    assert_eq!(
        count_rows(
            &db,
            "message_deliveries WHERE doc->>'$.eventKey'='attendance.recorded'"
        ),
        2
    );
    assert_eq!(
        count_rows(
            &db,
            "message_deliveries WHERE subject='second-account' AND doc->>'$.title' LIKE '%Late' AND doc->>'$.body' LIKE '%Daily attendance%'"
        ),
        1
    );
    assert_eq!(
        count_rows(
            &db,
            "message_deliveries WHERE subject='owner' AND doc->>'$.title' LIKE '%En retard' AND doc->>'$.body' LIKE '%Appel du jour%'"
        ),
        1
    );
    Ok(())
}
#[test]
fn elevated_access_includes_current_human_grants_only() -> Result<()> {
    let db = school();
    let store = Store::open(Native(&db), &SchoolId::new("eden")?)?;
    let needs = |t: Instant| {
        edaya_application::accounts::school_privileged(&store, &SubjectId::new("owner")?, t)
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

#[cfg(feature = "staging-seed")]
#[test]
fn staging_demo_reset_is_scoped_to_marked_schools() {
    use edaya_sqlite::demo::{Action, IDS, MARKERS, Plan};
    let output = std::process::Command::new("node")
        .args(["--input-type=module", "-e",
               "import {demoData} from './scripts/demo-data.mjs'; process.stdout.write(await demoData())"])
        .output().unwrap();
    assert!(output.status.success());
    let mut data: Value = serde_json::from_slice(&output.stdout).unwrap();
    let schools: [InitialSchool; 2] = serde_json::from_value(data["schools"].take()).unwrap();
    let tenants = serde_json::from_value(data["tenants"].take()).unwrap();
    let subjects = ["staff".into(), "teacher".into(), "guardian".into()];
    let mut plan = Plan {
        action: Action::Seed,
        cohort: "original".into(),
        recipe: "v1".into(),
    };
    let platform = Connection::open_in_memory().unwrap();
    platform
        .execute_batch(edaya_sqlite::platform::SCHEMA)
        .unwrap();
    platform.execute_batch(MARKERS).unwrap();
    let directory = Native(&platform);
    directory
        .execute(
            "INSERT INTO membership_index(subject, school) VALUES('other','other')",
            &[],
        )
        .unwrap();
    directory
        .execute("INSERT INTO system_settings(slot,doc) VALUES(1,'{}')", &[])
        .unwrap();
    plan.platform(&directory, &tenants, &subjects, false)
        .unwrap();
    let school = Connection::open_in_memory().unwrap();
    school.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
    school.execute_batch(SCHEMA).unwrap();
    school.execute_batch(MARKERS).unwrap();
    let db = Native(&school);
    let stats = plan.school(&db, &schools[0], false).unwrap();
    assert_eq!(stats["students"], 30);
    db.execute(
        "UPDATE students SET doc=json_set(doc,'$.firstName','Edited')",
        &[],
    )
    .unwrap();
    plan.school(&db, &schools[0], false).unwrap();
    let edited = "SELECT id AS doc FROM students WHERE doc->>'$.firstName'='Edited'";
    assert_eq!(db.documents(edited, &[]).unwrap().len(), 30);
    plan.action = Action::Reset;
    plan.platform(&directory, &tenants, &subjects, false)
        .unwrap();
    assert_eq!(
        directory
            .documents(
                "SELECT subject AS doc FROM membership_index WHERE school='other'",
                &[]
            )
            .unwrap(),
        ["other"]
    );
    assert_eq!(
        directory
            .documents("SELECT doc FROM system_settings", &[])
            .unwrap(),
        ["{}"]
    );
    assert_eq!(plan.school(&db, &schools[0], false).unwrap(), stats);
    assert!(db.documents(edited, &[]).unwrap().is_empty());
    // Neither an unrelated school nor a colliding ID without the marker may be touched.
    assert_eq!(plan.school(&db, &schools[1], false), Err(Error::Forbidden));
    db.execute("DELETE FROM demo_seeds", &[]).unwrap();
    directory
        .execute("DELETE FROM demo_seeds WHERE school=?", &[IDS[0]])
        .unwrap();
    for action in [Action::Seed, Action::Verify, Action::Reset] {
        plan.action = action;
        assert!(matches!(
            plan.school(&db, &schools[0], false),
            Err(Error::Conflict("demo_unmanaged_school", _))
        ));
        assert!(matches!(
            plan.platform(&directory, &tenants, &subjects, false),
            Err(Error::Conflict("demo_unmanaged_school", _))
        ));
    }
    assert_eq!(
        db.documents("SELECT id AS doc FROM students", &[])
            .unwrap()
            .len(),
        30
    );
}
