use super::{Cost, Meter, school};
use edaya_school::{
    domain::{
        ActorId, Assurance, Grant, Kind, Principal, Profile, Result, SchoolId, Scope, SubjectId,
        YearId, access::authorization::Actor, imports::*,
    },
    ports::imports::Imports,
    services::imports as app,
};
use edaya_sqlite::{Sql, Store};
use rusqlite::params_from_iter;
use serde_json::json;
use std::cell::Cell;

// Count calls across the SQLite driver boundary, including statements which affect many rows.
struct Writer<'a> {
    meter: Meter<'a>,
    writes: &'a Cell<usize>,
}
impl Sql for Writer<'_> {
    fn execute(&self, sql: &str, args: &[&str]) -> Result<()> {
        self.meter.0.execute(sql, params_from_iter(args)).unwrap();
        self.writes.set(self.writes.get() + 1);
        Ok(())
    }
    fn documents(&self, sql: &str, args: &[&str]) -> Result<Vec<String>> {
        self.meter.documents(sql, args)
    }
}

fn staff(school: &SchoolId) -> Result<Actor> {
    let principal = Principal {
        subject: SubjectId::new("owner")?,
        assurance: Assurance::Verified,
        teacher_scope: None,
    };
    let profile = Profile {
        school_id: school.clone(),
        actor_id: ActorId::new("staff")?,
        subject_id: principal.subject.clone(),
        kind: Kind::Staff,
        grants: [
            "WORKSPACE_ACCESS",
            "STUDENT_MANAGE",
            "STUDENT_READ",
            "CLASS_READ",
            "SCHOOL_STRUCTURE_READ",
        ]
        .into_iter()
        .map(|key| Grant {
            permission: key.into(),
            source: "staff".into(),
            scopes: vec![Scope::School],
            academic_year_id: None,
            starts_at: None,
            ends_at: None,
        })
        .collect(),
    };
    Actor::select(
        &principal,
        school,
        profile,
        Some(YearId::new("y")?),
        "2026-01-06T00:00:00Z".parse().unwrap(),
    )
}

#[test]
fn upload_and_review_students_in_batches() -> Result<()> {
    let db = school();
    db.execute_batch(r#"INSERT INTO school(slot,doc) VALUES(1,'{"id":"eden"}')"#)
        .unwrap();
    let school = SchoolId::new("eden")?;
    let actor = staff(&school)?;
    let cost = Cost::default();
    let writes = Cell::new(0);
    let repo = Store::open(
        Writer {
            meter: Meter(&db, &cost),
            writes: &writes,
        },
        &school,
    )?;
    let at = "2026-01-06T00:00:00Z".parse().unwrap();
    let b = app::create(&repo, &actor, YearId::new("y")?, Mode::M, None, at)?;
    let file = Upload {
        batch_id: b.id.clone(),
        file_id: None,
        kind: ImportKind::Students,
        file_name: "names.csv".into(),
    };
    let parsed = Parsed {
        sheet: None,
        headers: ["source_id", "identifier", "first_name", "last_name"]
            .map(String::from)
            .into(),
        rows: (0..256)
            .map(|i| Line {
                row: i + 2,
                cells: vec![
                    json!(format!("source{i}")),
                    json!(format!("NAME{i}")),
                    json!("Ana"),
                    json!("Kouamé"),
                ],
            })
            .collect(),
    };
    cost.take("setup");
    writes.set(0);
    app::submit(&repo, &actor, file, parsed, "hash".into(), "rev".into(), at)?;
    let (reads, _) = cost.take("submit 256");
    let n = writes.take();
    eprintln!("submit {n} writes, {reads} reads");
    assert!(
        reads <= 10 && n <= 10,
        "submit used {reads} reads, {n} writes"
    );
    assert_eq!(repo.import_progress(&b.id)?.0, 1);
    cost.take("progress");
    let detail = app::validate(&repo, &actor, &b.id, false, at)?;
    let (reads, _) = cost.take("validate 256");
    let n = writes.take();
    eprintln!("validate {n} writes, {reads} reads");
    assert!(
        reads <= 20 && n <= 10,
        "validate used {reads} reads, {n} writes"
    );
    assert_eq!(
        detail.counts.get("pending"),
        Some(&256),
        "{:?}",
        detail.counts
    );
    // A worker advancing a nearly finished file should not scan its completed rows.
    db.execute_batch("SAVEPOINT scheduling").unwrap();
    db.execute("UPDATE import_rows SET doc=json_set(doc,'$.outcome','created') WHERE id <> (SELECT max(id) FROM import_rows)", []).unwrap();
    let rows = repo.import_rows(&b.id)?;
    let full_batch = cost.take("load all 256 rows").1;
    let heads = repo.import_heads(&b.id)?;
    let pending = cost.take("one pending row after 255 completed").1;
    assert_eq!(heads.len(), 1);
    assert_eq!(heads[0].id, rows.last().unwrap().id);
    assert!(pending < 300 && pending < full_batch);
    assert!(
        repo.import_people(ImportKind::Students, "absent", "NEW-01")?
            .is_empty()
    );
    assert!(cost.take("person recheck").1 < 150);
    db.execute(
        "UPDATE classes SET doc=json_set(doc,'$.capacity',10) WHERE id='b'",
        [],
    )
    .unwrap();
    db.execute(
        "UPDATE enrollments SET doc=json_set(doc,'$.status','closed') WHERE class='b'",
        [],
    )
    .unwrap();
    db.execute("UPDATE import_rows SET doc=json_set(doc,'$.proposed.classGroupId','b') WHERE doc->>'$.outcome'='pending'", []).unwrap();
    assert_eq!(
        repo.import_class_load(&b.id, &YearId::new("y")?, "b")?,
        Some((10, 1))
    );
    assert!(cost.take("one requested seat").1 < 250);
    db.execute_batch("ROLLBACK TO scheduling; RELEASE scheduling")
        .unwrap();
    let (_, counts) = app::status(&repo, &actor, &b.id)?;
    assert_eq!(counts, detail.counts);
    assert!(cost.take("status").0 <= 6);
    let (data, cursor) = app::export(
        &repo,
        &actor,
        ImportKind::Students,
        YearId::new("y")?,
        Some("s270"),
        10,
        at,
    )?;
    assert_eq!(cursor.as_deref(), Some("s280"));
    assert_eq!(data.rows.len(), 10);
    let class = data
        .headers
        .iter()
        .position(|key| key == "class_id")
        .unwrap();
    assert_eq!(data.rows[0][class], "b");
    assert_eq!(data.rows[1][class], "a");
    assert!(cost.take("student export").1 < 1200);
    Ok(())
}

#[test]
fn history_seeks_to_the_cursor_and_skips_inactive_batches() -> Result<()> {
    let db = school();
    db.execute_batch(r#"INSERT INTO school(slot,doc) VALUES(1,'{"id":"eden"}')"#)
        .unwrap();
    let school = SchoolId::new("eden")?;
    let actor = staff(&school)?;
    let cost = Cost::default();
    let repo = Store::open(Meter(&db, &cost), &school)?;
    let at = "2026-01-06T00:00:00Z".parse().unwrap();
    let batch = app::create(
        &Store::open(edaya_sqlite_native::Native(&db), &school)?,
        &actor,
        YearId::new("y")?,
        Mode::M,
        None,
        at,
    )?;
    db.execute(
        r#"
        WITH RECURSIVE seq(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM seq WHERE i<4096)
        INSERT INTO import_batches(id,doc)
        SELECT printf('x%04d',i),json_set(doc,'$.id',printf('x%04d',i),'$.createdAt',
         strftime('%Y-%m-%dT%H:%M:%fZ', '2026-01-01',printf('+%d seconds',i/2)))
        FROM seq CROSS JOIN import_batches WHERE id=?
    "#,
        [&batch.id],
    )
    .unwrap();
    cost.take("setup");
    let page = repo.import_history(Some("x0040"), 25)?;
    assert_eq!(page.len(), 25);
    assert_eq!(page[0].id, "x0039");
    assert!(cost.take("history cursor").1 < 1500);
    assert!(repo.import_running()?.is_none());
    assert!(cost.take("idle import queue").1 < 100);
    assert!(repo.import_history(Some("missing"), 25)?.is_empty());
    db.execute_batch("UPDATE import_batches SET doc=json_set(doc,'$.createdAt','2026-01-01T00:00:00.000Z');
        UPDATE import_batches SET doc=json_set(doc,'$.state','running') WHERE id IN ('x0011','x4070');").unwrap();
    cost.take("missing cursor");
    let page = repo.import_history(Some("x0040"), 25)?;
    assert_eq!(page[0].id, "x0039");
    assert_eq!(page[24].id, "x0015");
    assert!(cost.take("shared timestamp").1 < 1500);
    assert_eq!(repo.import_running()?.unwrap().id, "x0011");
    assert!(cost.take("first running batch").1 < 100);
    Ok(())
}
