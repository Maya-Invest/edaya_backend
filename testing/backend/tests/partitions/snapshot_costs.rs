//! School reference refresh response bodies, excluding the initial subscription.
//! cargo test --locked -p edaya-tests --test partitions snapshot_costs -- --nocapture
use super::{Connection, Key, Native, Partition, db, json};
use edaya_school::{
    domain::{Error, SchoolId, StudentId},
    ports::people::Registry,
};
use edaya_sqlite::{
    InitialSchool, Store,
    partition::{Lease, SCHOOL_PROJECTIONS, WATCH},
};
use serde_json::Value;

const IMPORT: usize = 100;

// Two equal cohorts. A year should receive only its own enrollments.
fn seed(source: &Native<'_>, size: usize) {
    let mut fixtures: Vec<Value> =
        serde_json::from_str(include_str!("../../fixtures/schools.json")).unwrap();
    let mut fixture = fixtures.remove(0);
    let existing = fixture["students"].as_array().unwrap().len();
    for class in fixture["classes"].as_array_mut().unwrap() {
        class["capacity"] = json!(size / 2);
    }
    let mut enrollments = Vec::new();
    for i in 1..=size {
        let student = format!("s{i}");
        if i > existing {
            fixture["students"].as_array_mut().unwrap().push(json!({
                "id":student, "schoolId":"eden", "status":"active",
                "firstName":"Élève", "lastName":format!("Test {i:04}")
            }));
        }
        let (year, class, date) = if i <= size / 2 {
            ("y1", "a", "2026-09-01T00:00:00Z")
        } else {
            ("y2", "b", "2027-09-01T00:00:00Z")
        };
        enrollments.push(json!({
            "id":format!("e{i}"), "studentId":student, "classGroupId":class,
            "academicYearId":year, "enrollmentIndex":1, "status":"active",
            "enrolledAt":date, "createdAt":date
        }));
    }
    fixture["enrollments"] = json!(enrollments);
    let school: InitialSchool = serde_json::from_value(fixture).unwrap();
    school.initialize(source).unwrap();
}

// Compare every column in every replicated table against a fresh, unmetered
// bootstrap. Keep row content out of failure diagnostics too.
fn rows(db: &Connection, table: &str) -> Vec<Vec<rusqlite::types::Value>> {
    let mut stmt = db
        .prepare(&format!("SELECT rowid,* FROM {table} ORDER BY rowid"))
        .unwrap();
    let columns = stmt.column_count();
    stmt.query_map([], |row| (0..columns).map(|i| row.get(i)).collect())
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

fn check_replica(
    school: &Partition<'_, Native<'_>>,
    target: &Key,
    replica: &Connection,
    enrollments: usize,
    students: usize,
) -> Value {
    let full = school.school_snapshot(target, true).unwrap();
    let control = db(target);
    Partition::open(&Native(&control), target)
        .unwrap()
        .install_school(&full)
        .unwrap();
    for table in full["tables"].as_object().unwrap().keys() {
        assert!(
            rows(&control, table) == rows(replica, table),
            "replica differs in {table}"
        );
    }
    assert_eq!(
        full["tables"]["students"].as_array().unwrap().len(),
        students
    );
    assert_eq!(
        full["tables"]["enrollments"].as_array().unwrap().len(),
        enrollments
    );
    full
}

#[test]
fn refresh_bytes_reconcile_with_installed_references() {
    eprintln!(
        "students,destination,change,attempt,table,changed,changed_row_bytes,rows,table_bytes,envelope_bytes,response_bytes"
    );
    for size in [10, 1500] {
        for target in [
            Key::SchoolYear("eden".into(), "y1".into()),
            Key::SchoolFinance("eden".into()),
            Key::SchoolAnalytics("eden".into()),
        ] {
            run(size, target);
        }
    }
}

fn run(size: usize, target: Key) {
    let key = Key::School("eden".into());
    let origin = db(&key);
    origin.execute_batch(SCHOOL_PROJECTIONS).unwrap();
    origin.execute_batch(WATCH).unwrap();
    let source = Native(&origin);
    seed(&source, size);
    let school = Partition::open(&source, &key).unwrap();
    let replica = db(&target);
    let driver = Native(&replica);
    let dest = Partition::open(&driver, &target).unwrap();
    let mut before = school.school_snapshot(&target, true).unwrap();
    dest.install_school(&before).unwrap();
    let store = Store::open(&source, &SchoolId::new("eden").unwrap()).unwrap();
    let mut student = store
        .registered_student(&StudentId::new("s1").unwrap())
        .unwrap()
        .unwrap();

    let enrollments = if matches!(target, Key::SchoolYear(..)) {
        size / 2
    } else {
        size
    };
    let mut at = 1_800_000_000_000;
    for (case, changed) in [("unchanged", 0), ("edit", 1), ("import", IMPORT)] {
        // The previous subscription has expired before the next source commit.
        at += 310_000;
        assert!(dest.lease(&key, "school", at).unwrap().is_none());
        let tx = origin.unchecked_transaction().unwrap();
        if changed == 1 {
            student.last_name = "Édité".into();
            store.update_student(&student).unwrap();
        } else if changed == IMPORT {
            for i in 1..=IMPORT {
                student.id = StudentId::new(&format!("import-{i}")).unwrap();
                store.insert_student(&student).unwrap();
            }
            school.imported().unwrap();
        }
        tx.commit().unwrap();
        let base = dest.versions().unwrap();
        let label = format!("{size},{},{case}", target.owner().binding());
        assert!(before["versions"] == base);
        let subscribe = |time| {
            let tx = origin.unchecked_transaction().unwrap();
            let reply = school
                .subscribe_school(&target, false, &base, time)
                .unwrap();
            tx.commit().unwrap();
            reply
        };
        let reply = subscribe(at);
        let (first, initial_bytes) = measure(reply, &before, &format!("{label},first"), changed);
        assert!(first.payload["base"] == base);
        assert_eq!(
            first.payload["tables"].as_object().unwrap().is_empty(),
            changed == 0
        );
        let rebuild = changed == IMPORT && !matches!(target, Key::SchoolAnalytics(_));
        assert_eq!(first.payload["rebuild"], rebuild);
        // An invalidation overtakes the first response. The destination must
        // reject the late ticket and subscribe again from the same base.
        dest.invalidate(&first.ticket).unwrap();
        school.forget(&first.ticket).unwrap();
        assert!(!dest.install(&first, at).unwrap());
        assert!(dest.versions().unwrap() == base);

        let reply = subscribe(at + 1);
        let (mut retry, retry_bytes) = measure(reply, &before, &format!("{label},retry"), changed);
        assert!(retry.ticket.token > first.ticket.token);
        assert!(retry.payload == first.payload);
        assert_eq!(initial_bytes, retry_bytes);
        // About 15% headroom over the larger measured envelope and 246 bytes
        // per student. Rebuilds also send fixed references and up to 230
        // bytes per enrollment. Other imports only send the students table.
        let ceiling = match changed {
            0 => 1050,
            1 => 1050 + 285 * size,
            _ if !rebuild => 26_000 + 285 * size,
            _ => 48_000 + 285 * size + 265 * enrollments,
        };
        assert!(
            initial_bytes <= ceiling,
            "{label} used {initial_bytes} bytes, limit {ceiling}"
        );
        // As in get_or_primary, persist the ticket with a marker, not a second copy of the snapshot.
        let snapshot = std::mem::replace(&mut retry.payload, json!(true));
        let tx = replica.unchecked_transaction().unwrap();
        assert!(dest.install(&retry, at + 1).unwrap());
        dest.install_school(&snapshot).unwrap();
        tx.commit().unwrap();
        dest.check(&retry.ticket, at + 1).unwrap();
        assert!(dest.versions().unwrap() == school.versions().unwrap());
        if changed > 0 {
            assert!(matches!(
                dest.install_school(&snapshot),
                Err(Error::Forbidden)
            ));
        } else {
            dest.install_school(&snapshot).unwrap();
        }
        assert!(dest.versions().unwrap() == school.versions().unwrap());
        let students = if changed == IMPORT {
            size + IMPORT
        } else {
            size
        };
        before = check_replica(&school, &target, &replica, enrollments, students);
    }
}

// Match runtime::access::subscribe and runtime::reply for a successful Subscribe.
// The envelope includes ticket, target, flags, version maps and the tables object.
// Charge each table its JSON key, colon, row array and any preceding comma.
fn measure(reply: Option<Lease>, before: &Value, label: &str, expected: usize) -> (Lease, usize) {
    let (status, mut body) = edaya_http::response(Ok(json!(reply)));
    assert_eq!(status, 200);
    let bytes = serde_json::to_vec(&body).unwrap();
    let tables = std::mem::replace(&mut body["payload"]["tables"], json!({}));
    let envelope = serde_json::to_vec(&body).unwrap().len();
    let mut total = 0;
    let mut sent = 0;
    let mut changes = 0;
    let mut changed_bytes = 0;
    for (i, (name, rows)) in tables.as_object().unwrap().iter().enumerate() {
        let encoded =
            json!(name).to_string().len() + 1 + rows.to_string().len() + usize::from(i != 0);
        let rows = rows.as_array().unwrap();
        // This fixture only updates in place and appends. Snapshot rows are in rowid order.
        let prior = before["tables"][name].as_array().unwrap();
        let mut changed = 0;
        let mut raw = 0;
        for (position, row) in rows.iter().enumerate() {
            if prior.get(position) != Some(row) {
                changed += 1;
                raw += row.to_string().len();
            }
        }
        assert_eq!(changed, if name == "students" { expected } else { 0 });
        eprintln!("{label},{name},{changed},{raw},{},{encoded},,", rows.len());
        changes += changed;
        changed_bytes += raw;
        sent += rows.len();
        total += encoded;
    }
    assert_eq!(changes, expected);
    assert_eq!(total + envelope, bytes.len());
    eprintln!(
        "{label},TOTAL,{changes},{changed_bytes},{sent},{total},{envelope},{}",
        bytes.len()
    );
    (serde_json::from_slice(&bytes).unwrap(), bytes.len())
}
