//! Measure SQLite VM instructions instead of wall time on a shared CI runner.
//! The limits allow headroom for planner changes while catching history scans.
use edaya_school::domain::Result;
use edaya_sqlite::{SCHEMA, Sql};
use rusqlite::{Connection, StatementStatus, params_from_iter};
use serde_json::{Value, json};
use std::cell::Cell;

#[path = "query_cost/communications.rs"]
mod communications;
#[path = "query_cost/documents.rs"]
mod documents;
#[path = "query_cost/imports.rs"]
mod imports;
#[path = "query_cost/notifications.rs"]
mod notifications;
#[path = "query_cost/platform.rs"]
mod platform;
#[path = "query_cost/read_models.rs"]
mod read_models;
#[path = "query_cost/references.rs"]
mod references;
#[path = "query_cost/requests/mod.rs"]
mod requests;
#[path = "query_cost/scheduling.rs"]
mod scheduling;

#[derive(Default)]
struct Cost {
    reads: Cell<usize>,
    steps: Cell<i32>,
    rows: Cell<usize>,
    bytes: Cell<usize>,
    target: Option<&'static str>,
    targeted: Cell<usize>,
    target_rows: Cell<usize>,
    target_steps: Cell<i32>,
}

impl Cost {
    fn take(&self, operation: &str) -> (usize, i32) {
        self.rows.take();
        self.bytes.take();
        self.targeted.take();
        self.target_rows.take();
        self.target_steps.take();
        let reads = self.reads.take();
        let steps = self.steps.take();
        eprintln!("{operation}: {reads} reads, {steps} VM steps");
        (reads, steps)
    }
}

struct Meter<'a>(&'a Connection, &'a Cost);

impl Sql for Meter<'_> {
    fn execute(&self, _: &str, _: &[&str]) -> Result<()> {
        panic!("unexpected write during a read")
    }

    fn documents(&self, sql: &str, args: &[&str]) -> Result<Vec<String>> {
        let mut stmt = self.0.prepare(sql).unwrap();
        let rows: Vec<String> = stmt
            .query_map(params_from_iter(args), |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        self.1.reads.set(self.1.reads.get() + 1);
        self.1
            .steps
            .set(self.1.steps.get() + stmt.get_status(StatementStatus::VmStep));
        self.1.rows.set(self.1.rows.get() + rows.len());
        self.1
            .bytes
            .set(self.1.bytes.get() + rows.iter().map(String::len).sum::<usize>());
        if self.1.target.is_some_and(|fragment| sql.contains(fragment)) {
            self.1.targeted.set(self.1.targeted.get() + 1);
            self.1
                .target_steps
                .set(self.1.target_steps.get() + stmt.get_status(StatementStatus::VmStep));
            self.1
                .target_rows
                .set(self.1.target_rows.get() + rows.len());
        }
        Ok(rows)
    }
}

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
            include_str!(
                "../../../crates/adapters/sqlite/src/school/read_models/sql/dashboard.sql"
            ),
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
