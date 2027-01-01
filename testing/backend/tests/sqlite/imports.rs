mod batches;
mod changes;
mod execution;
mod review;
use super::*;

use edaya_school::services::{imports as app, onboarding::link::Issuer};

fn create(db: &mut Database) -> Value {
    let b = post(
        db,
        "imports/create",
        json!({"academicYearId":"y1","enrollmentEffectiveDate":"2026-09-20"}),
    )
    .unwrap();
    json!({"batchId":b["id"]})
}
fn upload(db: &mut Database, id: &Value, kind: &str, headers: &[&str], cells: Value) -> Value {
    let input = json!({"batchId":id["batchId"],"type":kind,"fileName":"source.csv"});
    let rev = post(db, "internal-import-authorization", input.clone()).unwrap();
    let rows: Vec<_> = cells
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .map(|(i, row)| json!({"row":i+2,"cells":row}))
        .collect();
    post(db,"internal-import-parsed",json!({"input":input,"parsed":{"headers":headers,"rows":rows},"revisionId":rev,"sha256":rev})).unwrap()
}
fn preview(db: &mut Database, id: &Value) -> Value {
    post(db, "imports/validate", id.clone()).unwrap()
}
fn confirm(db: &mut Database, d: &Value) -> Result<Value> {
    let b = &d["batch"];
    post(
        db,
        "imports/confirm",
        json!({"batchId":b["id"],"revision":b["revision"],"previewDigest":b["previewDigest"]}),
    )
}
fn step(db: &mut Database) -> Result<bool> {
    let school = SchoolId::new("eden")?;

    let now = "2026-09-20T08:30:00Z".parse().unwrap();
    let issuer = Issuer {
        vault: &edaya_http::invitation::Security(None),
        policy: None,
        methods: Default::default(),
        now,
    };
    let mut failed = None;
    let result = edaya_foundation::atomic(db, |tx| {
        let store = Store::open(FixtureSql(tx), &school)?;
        app::advance(&store, &issuer, now, |e| failed = Some(e))
    });
    if let Some(e) = failed {
        app::failed(&Store::open(FixtureSql(db), &school)?, e, now)?
    }
    result
}
#[edaya_foundation::scenario]
fn import_validation_blocks_the_entire_over_capacity_cohort() {
    let mut db = curriculum_school();
    let id = create(&mut db);
    upload(
        &mut db,
        &id,
        "students",
        &["identifier", "first_name", "last_name", "class_id"],
        json!([["AA", "A", "B", "a"], ["BB", "B", "C", "a"]]),
    );
    let d = preview(&mut db, &id);
    assert_eq!(d["counts"], json!({"blocked":2}), "{d}");
    assert_eq!(
        d["rows"][0]["issues"][0]["code"],
        "IMPORT_CLASS_CAPACITY_CONFLICT"
    );
    assert!(matches!(
        confirm(&mut db, &d),
        Err(Error::Conflict("IMPORT_NO_READY_ROWS", _))
    ));
}
#[edaya_foundation::scenario]
fn import_row_failure_reverts_registration_before_retry() {
    let mut db = school_before_fee_enrollment(true);
    let id = create(&mut db);
    upload(
        &mut db,
        &id,
        "students",
        &["identifier", "first_name", "last_name", "class_id"],
        json!([["EXAMPLE", "A", "B", "a"]]),
    );
    let d = preview(&mut db, &id);
    assert_eq!(d["counts"], json!({"pending":1}), "{d}");
    confirm(&mut db, &d).unwrap();
    db.execute_batch("CREATE TRIGGER reject_import BEFORE INSERT ON enrollments BEGIN SELECT RAISE(ABORT,'forced'); END;").unwrap();
    assert_eq!(step(&mut db), Err(Error::Storage));
    let count = |db: &Database| {
        db.query_row(
            "SELECT count(*) FROM students WHERE doc->>'$.identifier'='EXAMPLE'",
            [],
            |r| r.get::<_, i64>(0),
        )
        .unwrap()
    };
    assert_eq!(count(&db), 0);
    db.execute_batch("DROP TRIGGER reject_import").unwrap();
    assert_eq!(step(&mut db), Ok(true));
    assert_eq!(count(&db), 1);
    step(&mut db).unwrap();
    assert_eq!(confirm(&mut db, &d).unwrap()["state"], "completed");
    // Imported placements do not request automatic billing like a Staff command.
    assert_eq!(
        count_rows(&db, "fee_runs WHERE doc->>'$.trigger'='enrollment_changed'"),
        0
    );
    let replay = preview(&mut db, &id);
    assert_eq!(
        replay["counts"],
        json!({"created":1,"studentsRegistered":1,"studentsEnrolled":1}),
        "{replay}"
    );
}
#[edaya_foundation::scenario]
fn import_authority_and_review_are_rechecked() {
    let mut db = curriculum_school();
    let id = create(&mut db);
    upload(
        &mut db,
        &id,
        "academic_disciplines",
        &["name"],
        json!([["Dance"]]),
    );
    let d = preview(&mut db, &id);
    post(
        &mut db,
        "commands/configure-academic-discipline",
        json!({"id":"dance","name":"Dance"}),
    )
    .unwrap();
    assert!(matches!(
        confirm(&mut db, &d),
        Err(Error::Conflict("IMPORT_PREVIEW_STALE", _))
    ));
    let id = create(&mut db);
    upload(
        &mut db,
        &id,
        "students",
        &["identifier", "first_name", "last_name"],
        json!([["B1", "New", "Name"]]),
    );
    let d = preview(&mut db, &id);
    confirm(&mut db, &d).unwrap();
    db.execute_batch(
        "UPDATE staff_members SET doc=json_set(doc,'$.isActive',json('false')) WHERE id='staff-id'",
    )
    .unwrap();
    assert_eq!(step(&mut db), Err(Error::Forbidden));
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM students WHERE doc->>'$.identifier'='B1'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
}
#[edaya_foundation::scenario]
fn import_reviewed_curriculum_offering_and_chapter() {
    let mut db = curriculum_school();
    let id = create(&mut db);
    upload(
        &mut db,
        &id,
        "subjects",
        &["grade_id", "name", "category_id", "is_optional"],
        json!([["g0", "Spanish", "languages", true]]),
    );
    upload(
        &mut db,
        &id,
        "class_offerings",
        &["class_id", "subject_name", "is_offered"],
        json!([["a", "Spanish", true]]),
    );
    upload(
        &mut db,
        &id,
        "chapters",
        &["grade_id", "subject_name", "name", "sequence"],
        json!([["g0", "Spanish", "Introduction", 1]]),
    );
    let d = preview(&mut db, &id);
    assert_eq!(d["counts"], json!({"pending":3}), "{d}");
    confirm(&mut db, &d).unwrap();
    for _ in 0..5 {
        if !step(&mut db).unwrap() {
            break;
        }
    }
    let done = post(&mut db, "imports/detail", id).unwrap();
    assert_eq!(done["batch"]["state"], "completed");
    assert!(
        done["rows"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["outcome"] == "created"
                || r["outcome"] == "updated"
                || r["outcome"] == "unchanged"),
        "{done}"
    );
    let found=db.query_row("SELECT count(*) FROM subject_matters m JOIN class_subjects c ON c.subject=m.doc->>'$.subjectId' WHERE c.class='a' AND c.doc->>'$.isOffered'=1 AND m.doc->>'$.name'='Introduction'",[],|r|r.get::<_,i64>(0)).unwrap();
    assert_eq!(found, 1);
}
#[edaya_foundation::scenario]
fn import_can_make_a_taught_optional_subject_required() {
    let mut db = curriculum_school();
    for (optional, outcome) in [(true, "created"), (false, "updated")] {
        let id = create(&mut db);
        upload(
            &mut db,
            &id,
            "subjects",
            &["grade_id", "name", "category_id", "is_optional"],
            json!([["g0", "Spanish", "languages", optional]]),
        );
        upload(
            &mut db,
            &id,
            "class_offerings",
            &["class_id", "subject_name", "is_offered"],
            json!([["a", "Spanish", true]]),
        );
        let mut d = preview(&mut db, &id);
        if !optional {
            // The school confirms that this row is the subject it already has.
            let rows = d["rows"].as_array().unwrap();
            let row = rows.iter().find(|r| r["type"] == "subjects").unwrap();
            let mut query = json!({"batchId":id["batchId"],"rowId":row["id"],"field":"target"});
            let choices = post(&mut db, "imports/candidates", query.clone()).unwrap();
            query["revision"] = choices["revision"].clone();
            query["decision"] = json!("update");
            query["targetId"] = choices["candidates"][0]["id"].clone();
            post(&mut db, "imports/resolve", query).unwrap();
            d = preview(&mut db, &id);
        }
        assert_eq!(d["counts"], json!({"pending":2}), "{d}");
        confirm(&mut db, &d).unwrap();
        for _ in 0..5 {
            if !step(&mut db).unwrap() {
                break;
            }
        }
        let done = post(&mut db, "imports/detail", id).unwrap();
        let rows = done["rows"].as_array().unwrap();
        assert!(rows.iter().all(|r| r["issues"] == json!([])), "{done}");
        assert!(
            rows.iter()
                .any(|r| r["type"] == "subjects" && r["outcome"] == outcome),
            "{done}"
        );
    }
}
#[edaya_foundation::scenario]
fn import_annual_references_reject_another_year() {
    let mut db = curriculum_school();
    let id = create(&mut db);
    upload(
        &mut db,
        &id,
        "students",
        &["identifier", "first_name", "last_name", "class_id"],
        json!([["EXAMPLE", "A", "B", "b"]]),
    );
    let d = preview(&mut db, &id);
    assert_eq!(
        d["rows"][0]["issues"][0]["code"],
        "IMPORT_REFERENCE_UNRESOLVED"
    );
}
#[edaya_foundation::scenario]
fn import_staged_family_and_receipt() {
    let mut db = fee_school(false);
    let id = create(&mut db);
    upload(
        &mut db,
        &id,
        "classes",
        &["name", "grade_id", "capacity", "attendance_mode"],
        json!([["Studio", "g0", 3, "daily"]]),
    );
    upload(
        &mut db,
        &id,
        "placement_statuses",
        &["name"],
        json!([["Boarding"]]),
    );
    upload(
        &mut db,
        &id,
        "students",
        &[
            "identifier",
            "first_name",
            "last_name",
            "class_name",
            "placement_status_name",
            "is_repeating",
        ],
        json!([["EXAMPLE", "A", "B", "Studio", "Boarding", "non"]]),
    );
    upload(
        &mut db,
        &id,
        "guardians",
        &["identifier", "first_name", "last_name"],
        json!([["IMP-G", "Ana", "B"]]),
    );
    upload(
        &mut db,
        &id,
        "guardian_relationships",
        &["guardian_identifier", "student_identifier", "is_primary"],
        json!([["IMP-G", "EXAMPLE", "oui"]]),
    );
    upload(
        &mut db,
        &id,
        "billing",
        &["student_identifier", "catalog_service_id"],
        json!([["EXAMPLE", "fee"]]),
    );
    upload(
        &mut db,
        &id,
        "payments",
        &[
            "student_identifier",
            "catalog_service_id",
            "reference",
            "amount",
            "method",
            "payment_date",
        ],
        json!([["EXAMPLE", "fee", "REC", 200, "espèces", "2026-09-23"]]),
    );
    let d = preview(&mut db, &id);
    assert_eq!(d["counts"], json!({"pending":7}), "{d}");
    confirm(&mut db, &d).unwrap();
    for _ in 0..10 {
        if !step(&mut db).unwrap() {
            break;
        }
    }
    let d = post(&mut db, "imports/detail", id.clone()).unwrap();
    assert_eq!(d["counts"]["created"], 7, "{}", d["counts"]);
    assert_eq!(d["counts"]["paymentsPosted"], 1);
    let retry = post(&mut db, "imports/retry", id).unwrap();
    assert_eq!(retry["counts"], d["counts"], "{retry}");
}

// Native timing only. Keep performance measurements out of shared behavioral snapshots.
#[cfg(all(feature = "local-fixtures", not(target_arch = "wasm32")))]
#[test]
#[ignore = "opt-in bulk registration benchmark"]
fn benchmark_student_import_execution() {
    use std::time::Instant;
    for n in [100, 1_000, 5_000, 10_000] {
        let mut db = curriculum_school();
        let input = Value::Array(
            (0..n)
                .map(|i| json!([format!("BENCH-{i}"), "Test", format!("Student {i}")]))
                .collect(),
        );
        let start = Instant::now();
        let batch = create(&mut db);
        upload(
            &mut db,
            &batch,
            "students",
            &["identifier", "first_name", "last_name"],
            input,
        );
        let uploaded = Instant::now();
        let detail = preview(&mut db, &batch);
        assert_eq!(detail["counts"], json!({"pending":n}));
        confirm(&mut db, &detail).unwrap();
        drop(detail);
        let approved = Instant::now();
        for _ in 0..=n {
            assert!(step(&mut db).unwrap());
        }
        assert!(!step(&mut db).unwrap());
        let finished = Instant::now();
        let status = post(&mut db, "imports/status", batch).unwrap();
        assert_eq!(status["batch"]["state"], "completed");
        assert_eq!(
            status["counts"],
            json!({"created":n, "studentsRegistered":n})
        );
        let saved: i64 = db
            .query_row(
                "SELECT count(*) FROM students WHERE doc->>'$.identifier' LIKE 'BENCH-%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(saved, n);
        eprintln!(
            "{n} students | submit {:?} | validate and confirm {:?} | execute {:?} | total {:?}",
            uploaded - start,
            approved - uploaded,
            finished - approved,
            finished - start
        );
    }
}
