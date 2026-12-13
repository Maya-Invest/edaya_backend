//! A parent write can hide a full scan of every child table, even if the
//! application looks up the parent by its primary key.
use super::school;
use edaya_sqlite::{SCHEMA, identity, platform};
use rusqlite::{Connection, StatementStatus};

#[test]
fn enforcing_references_never_scans_a_child_table() {
    let mut failures = Vec::new();
    for (name, schema) in [
        ("school", SCHEMA),
        ("platform", platform::SCHEMA),
        ("identity", identity::SCHEMA),
    ] {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
        db.execute_batch(schema).unwrap();
        let mut parents=db.prepare("SELECT DISTINCT fk.[table] FROM sqlite_schema s, pragma_foreign_key_list(s.name) fk WHERE s.type='table' ORDER BY 1").unwrap();
        for table in parents.query_map([], |r| r.get::<_, String>(0)).unwrap() {
            let table = table.unwrap();
            let mut query = db
                .prepare(&format!(
                    "EXPLAIN QUERY PLAN DELETE FROM {table} WHERE rowid=?"
                ))
                .unwrap();
            for step in query.query_map([1], |r| r.get::<_, String>(3)).unwrap() {
                let step = step.unwrap();
                if step.starts_with("SCAN ") {
                    failures.push(format!("{name}.{table}: {step}"));
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "Unindexed foreign keys\n{}",
        failures.join("\n")
    );
}

#[test]
fn updating_a_student_or_deleting_an_empty_year_skips_unrelated_history() {
    let db = school();
    db.execute_batch(r#"
        PRAGMA foreign_keys=ON;
        INSERT INTO years(doc) VALUES('{"id":"spare","startDate":"2025-01-01","endDate":"2025-12-31"}');
        INSERT INTO academic_periods(doc) VALUES('{"id":"p","academicYearId":"y"}');
        WITH RECURSIVE seq(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM seq WHERE n<4096)
        INSERT INTO dashboard_grading SELECT 'exam'||n,'p','a','s002',1 FROM seq;
        INSERT INTO dashboard_dues SELECT assessment, 'term', 'y', student, NULL, 10,'fee' FROM dashboard_grading;
        INSERT INTO dashboard_reports SELECT assessment,period,student,1 FROM dashboard_grading;
    "#).unwrap();
    let write = |sql: &str| {
        let mut s = db.prepare(sql).unwrap();
        assert_eq!(s.execute([]).unwrap(), 1);
        s.get_status(StatementStatus::VmStep)
    };
    let student =
        write("UPDATE students SET doc=json_set(doc,'$.firstName','Anne') WHERE id='s001'");
    let year = write("DELETE FROM years WHERE id='spare'");
    eprintln!("student update {student}, empty year deletion {year} VM steps");
    assert!(student < 1200 && year < 1200);
}
