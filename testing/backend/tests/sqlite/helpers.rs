use super::*;
use edaya_school::domain::read_models::directory;

pub(super) fn school() -> Connection {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
    db.execute_batch(SCHEMA).unwrap();
    let fixtures: Vec<InitialSchool> =
        serde_json::from_str(include_str!("../../fixtures/schools.json")).unwrap();
    fixtures[0].initialize(&Native(&db)).unwrap();
    db
}

pub(super) fn post(db: &mut Connection, path: &str, payload: Value) -> Result<Value> {
    request(db, "POST", path, payload)
}

pub(super) fn request(
    db: &mut Connection,
    method: &str,
    path: &str,
    payload: Value,
) -> Result<Value> {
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

pub(super) fn enroll(db: &mut Connection) {
    post(
        db,
        "commands/enroll-student",
        json!({"studentId":"s1","classGroupId":"a","id":"e1"}),
    )
    .unwrap();
}

pub(super) fn submission() -> Value {
    json!({"requestId":"once","expectedVersion":0,"occurrence":{"kind":"daily","classGroupId":"a","date":"2026-09-02"},
        "entries":[{"status":"present","studentId":"s1"}]})
}

pub(super) const SUBMIT: &str = "commands/submit-attendance";

pub(super) fn assert_counts(db: &Connection, expected: i64) {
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

pub(super) fn family_read(
    db: &Connection,
    path: &str,
    payload: Value,
    year: &str,
) -> Result<Value> {
    let school = SchoolId::new("eden")?;
    let repo = Store::open(Native(db), &school)?;
    dispatch(
        &repo,
        SchoolRequest {
            policy: None,
            school,
            method: if path.starts_with("guardian/")
                || path.starts_with("entities/class-groups/")
                || path == "inbox/deliveries"
            {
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

pub(super) fn platform_db() -> Connection {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
    db.execute_batch(edaya_sqlite::platform::SCHEMA).unwrap();
    let fixtures: edaya_sqlite::platform::InitialPlatform =
        serde_json::from_str(include_str!("../../fixtures/platform.json")).unwrap();
    fixtures.initialize(&Native(&db)).unwrap();
    db
}

pub(super) fn platform_call(
    db: &Connection,
    subject: &str,
    path: &str,
    body: Value,
) -> Result<Value> {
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

pub(super) fn copy_class(db: &Connection, id: &str, name: &str) {
    db.execute("INSERT INTO classes(doc,label_key,id_key) SELECT json_set(doc,'$.id',?1,'$.name',?2),?3,?4 FROM classes WHERE id='a'",
        [id, name, &directory::french_sort_key(name).unwrap(), &directory::french_sort_key(id).unwrap()]).unwrap();
}

pub(super) fn setup_subjects(db: &Connection) {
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

pub(super) fn choose_subject(db: &Connection, offering: &str, placement: &str) {
    let data = json!({"id":format!("choice-{offering}"),"studentClassEnrollmentId":placement,"classSubjectId":offering,
        "source":"explicit","scope":"periods","periods":[{"periodId":"p1","activatedAt":"2026-09-02T00:00:00Z","startsAt":"2026-09-01T00:00:00Z","endsAt":"2026-12-01T00:00:00Z"}],
        "enrolledAt":"2026-09-02T00:00:00Z","createdAt":"2026-09-01T00:00:00Z"});
    db.execute(
        "INSERT INTO subject_enrollments(doc) VALUES(?)",
        [data.to_string()],
    )
    .unwrap();
}

pub(super) fn teacher_request(
    db: &mut Connection,
    method: &str,
    path: &str,
    body: Value,
) -> Result<Value> {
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

pub(super) fn marks_db() -> Connection {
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

pub(super) fn write_scores() -> Value {
    json!({"requestId":"batch","assessmentId":"quiz","expectedRevision":0,"results":[{"id":"first","studentId":"s1","score":14}]})
}

pub(super) fn grade_page(db: &mut Connection) -> Result<bool> {
    let tx = db.transaction().unwrap();
    let repo = Store::open(Native(&tx), &SchoolId::new("eden")?)?;
    let result = edaya_school::services::assessments::grading::advance(
        &repo,
        "2026-12-12T09:30:00Z".parse().unwrap(),
    )?;
    tx.commit().unwrap();
    Ok(result)
}

pub(super) fn count_rows(db: &Connection, name: &str) -> u32 {
    db.query_row(&format!("SELECT count(*) FROM {name}"), [], |r| r.get(0))
        .unwrap()
}

pub(super) fn fee_school(automatic: bool) -> Connection {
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

pub(super) fn curriculum_school() -> Connection {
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
