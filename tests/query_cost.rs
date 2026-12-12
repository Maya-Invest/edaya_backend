//! Measure SQLite VM instructions instead of wall time on a shared CI runner.
//! The limits allow headroom for planner changes while catching history scans.
use edaya_sqlite::SCHEMA;
use rusqlite::{Connection, StatementStatus, params_from_iter};
use serde_json::{Value, json};

fn school() -> Connection {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(SCHEMA).unwrap();
    db.execute_batch(r#"
        INSERT INTO years(doc) VALUES
            ('{"id":"y","startDate":"2026-01-01","endDate":"2026-12-31"}');
        INSERT INTO classes(label_key,id_key,doc) VALUES
            ('A','a','{"id":"a","academicYearId":"y","name":"A"}'),
            ('B','b','{"id":"b","academicYearId":"y","name":"B"}');
        WITH RECURSIVE numbers(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM numbers WHERE n<300)
        INSERT INTO students(sort_key,name_key,reverse_key,identifier_key,compact_key,global_key,doc)
            SELECT printf('%04d',n),'','','','','',
              json_object('id',printf('s%03d',n),'firstName','Same','lastName',printf('%04d',301-n),'status','active')
            FROM numbers;
        INSERT INTO enrollments(doc)
            SELECT json_object('id','e'||id,'studentId',id,'classGroupId',CASE WHEN rowid%2=0 THEN 'a' ELSE 'b' END,
                'academicYearId','y','enrollmentIndex',2,'status','active') FROM students;
    "#).unwrap();
    db
}

fn measure(db: &Connection, sql: &str, bindings: &[&str]) -> (Value, i32) {
    let mut stmt = db.prepare(sql).unwrap();
    let result: String = stmt
        .query_row(params_from_iter(bindings), |row| row.get(0))
        .unwrap();
    (
        serde_json::from_str(&result).unwrap(),
        stmt.get_status(StatementStatus::VmStep),
    )
}

#[test]
fn directory_keeps_scoped_order_without_scanning_grades_per_student() {
    let db = school();
    db.execute_batch(r#"
        INSERT INTO academic_periods(doc) VALUES('{"id":"p","academicYearId":"y"}');
        WITH tests(id) AS (VALUES('a'),('b'),('c'),('d'),('e'),('f'))
        INSERT INTO dashboard_grading SELECT t.id,'p',e.class,e.student,1 FROM tests t CROSS JOIN enrollments e;
        INSERT INTO grade_scores SELECT assessment,student,15,20,1 FROM dashboard_grading;
        INSERT INTO enrollments(doc) VALUES
            ('{"id":"old","studentId":"s300","academicYearId":"y","classGroupId":"b","enrollmentIndex":1,"status":"closed"}');
    "#).unwrap();
    let sql = concat!(
        include_str!("../crates/sqlite/src/matching_students.sql"),
        include_str!("../crates/sqlite/src/student_directory.sql")
    )
    .replace("/*order*/", "doc->>'$.lastName',doc->>'$.firstName',id");
    let mut args = json!({
        "year":"y","search":"","compact":"","all":true,"view":false,"pending":false,
        "history":true,"offset":0,"limit":30,
        "grades":[{"id":"y","all":true}],"placements":[{"id":"y","all":true}]
    });
    let (page, steps) = measure(&db, &sql, &[&args.to_string()]);
    assert_eq!(page["total"], 300);
    assert_eq!(page["rows"].as_array().unwrap().len(), 30);
    assert_eq!(page["rows"][0]["enrollmentId"], "es300");
    assert_eq!(page["rows"][0]["average"], 15.0);
    assert_eq!(page["rows"][29]["id"], "s271");
    assert!(steps < 200_000, "directory used {steps} VM steps");

    args["all"] = json!(false);
    args["classes"] = json!(["a"]);
    args["placements"] = json!([{"id":"y","classes":["b"]}]);
    let (restricted, _) = measure(&db, &sql, &[&args.to_string()]);
    assert_eq!(restricted["total"], 150);
    assert_eq!(restricted["rows"][0]["enrollmentId"], "old");
    assert_eq!(restricted["rows"][1]["id"], "s298");
    assert_eq!(restricted["rows"][1]["enrollmentId"], Value::Null);
    args["offset"] = json!(150);
    let (empty, _) = measure(&db, &sql, &[&args.to_string()]);
    assert_eq!(empty["total"], 150);
    assert_eq!(empty["rows"], json!([]));
}

#[test]
fn dashboard_counts_pending_once_and_avoids_scanning_historical_marks() {
    let db = school();
    db.execute_batch(r#"
        WITH RECURSIVE days(n) AS (VALUES(0) UNION ALL SELECT n+1 FROM days WHERE n<100)
        INSERT INTO attendance_sheets(doc)
            SELECT json_object('id',c.id||n,'classGroupId',c.id,'kind','daily',
                'date',date('2025-12-31','+'||n||' days'))
            FROM days CROSS JOIN classes c;
        INSERT INTO attendance_marks(doc)
            SELECT json_object('id',s.id||e.student,'studentId',e.student,'sheetId',s.id,
                'status',CASE WHEN e.student='s002' THEN 'absent' ELSE 'present' END,
                'justificationStatus',CASE WHEN e.student IN ('s001','s002') AND s.day<='2026-01-02' THEN 'pending' END)
            FROM attendance_sheets s JOIN enrollments e ON s.class=e.class;
    "#).unwrap();
    let dashboard = |scope: Value| {
        measure(
            &db,
            include_str!("../crates/sqlite/src/dashboard.sql"),
            &[
                "y",
                "",
                "2026-01-02",
                "2026-01-02T12:00:00Z",
                &scope.to_string(),
            ],
        )
    };
    let (full, steps) =
        dashboard(json!({"attendance":true,"students":true,"enrollment":true,"classes":["a","b"]}));
    assert_eq!(full["totals"]["attendance"], 300);
    assert_eq!(full["totals"]["present"], 299);
    assert_eq!(full["totals"]["absent"], 1);
    assert_eq!(full["totals"]["pending"], 4);
    assert!(steps < 350_000, "dashboard used {steps} VM steps");
    let (scoped, _) = dashboard(json!({"attendanceClasses":["a"],"attendanceIds":["s003"]}));
    assert_eq!(scoped["totals"]["attendance"], 151);
    assert_eq!(scoped["totals"]["pending"], 2);
    let (hidden, _) = dashboard(json!({}));
    assert_eq!(hidden["totals"]["attendance"], 0);
    assert_eq!(hidden["totals"]["pending"], 0);
}
