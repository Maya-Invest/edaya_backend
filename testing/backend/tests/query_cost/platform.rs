use super::{Cost, Meter};
use edaya_identity::ports::Store;
use edaya_platform::{
    domain::{AuditFilter, JobsFilter, Result},
    ports::Monitoring,
};
use edaya_sqlite::{
    identity::{self, IdentityStore},
    platform::{self, PlatformStore},
};
use rusqlite::Connection;
use serde_json::json;

#[test]
fn count_only_current_unexpired_sessions_for_the_requested_account() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(identity::SCHEMA).unwrap();
    db.execute_batch(r#"
        INSERT INTO identity_rows VALUES
          ('account','a','{"securityVersion":2}',0),
          ('session','live','{"accountId":"a","version":2}',1001),
          ('session','expired','{"accountId":"a","version":2}',1000),
          ('session','revoked','{"accountId":"a","version":1}',1500);
        WITH RECURSIVE seq(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM seq WHERE n<4096)
        INSERT INTO identity_rows SELECT 'session','z'||n,'{"accountId":"b","version":2}',2000 FROM seq;
    "#).unwrap();
    let cost = Cost::default();
    let repo = IdentityStore(Meter(&db, &cost));
    assert_eq!(repo.sessions("a", 1000).unwrap(), 1);
    let sessions = cost.take("account sessions").1;
    assert_eq!(repo.sessions("b", 1000).unwrap(), 0);
    assert!(sessions < 200, "sessions {sessions}");
}

#[test]
fn administrative_pages_isolate_schools_and_usage_windows() -> Result<()> {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(platform::SCHEMA).unwrap();
    db.execute_batch(r#"
        CREATE TEMP TABLE archive AS
        WITH RECURSIVE seq(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM seq WHERE n<4096)
        SELECT 'z'||n AS id FROM seq;
        INSERT INTO platform_audit SELECT id,'other','other','create','tenant',id,NULL,'succeeded','2026-04-04T00:00:00Z' FROM archive;
        INSERT INTO platform_audit VALUES('entry','staff','a','create','tenant','t',NULL,'succeeded','2026-04-03T10:00:00Z');
        INSERT INTO platform_jobs(id,school,status,version,kind,updated_at)
        SELECT id,'other','completed',1,'document.render','2026-04-04T00:00:00Z' FROM archive;
        INSERT INTO platform_jobs(id,school,status,version,kind,updated_at) VALUES
         ('first','a','failed',1,'document.render','2026-04-03T10:00:00Z'),
         ('second','a','dead',2,'document.render','2026-04-03T10:00:00Z');
        INSERT INTO daily_usage SELECT id,'2023-01-01','human',1 FROM archive;
        INSERT INTO daily_usage VALUES ('a','2026-04-01','human',1),('a','2026-04-04','human',2),
          ('b','2026-03-20','human',1),('b','2026-03-10','machine',3),('a','2026-04-01','machine',15);
    "#).unwrap();
    let cost = Cost::default();
    let repo = PlatformStore::new(Meter(&db, &cost));
    let load = repo.usage("2026-04-04".parse().unwrap())?;
    assert_eq!(load.coverage_start.unwrap().to_string(), "2023-01-01");
    assert_eq!(
        (
            load.human_active7,
            load.human_active30,
            load.machine_requests30
        ),
        (1, 2, 18)
    );
    let usage = cost.take("usage window").1;
    let audit: AuditFilter = serde_json::from_value(
        json!({"schoolId":"a","actorId":"staff","from":"2026-04-03T12:00:00+02:00"}),
    )
    .unwrap();
    let records = repo.activity(&audit)?;
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].id, "entry");
    let activity = cost.take("school activity").1;
    let cutoff: AuditFilter =
        serde_json::from_value(json!({"to":"2026-04-03T05:00:00-05:00"})).unwrap();
    assert_eq!(repo.activity(&cutoff)?[0].id, "entry");
    assert!(cost.take("activity through an inclusive instant").1 < 250);
    let mut filter: JobsFilter =
        serde_json::from_value(json!({"schoolId":"a","retryable":true})).unwrap();
    let jobs = repo.diagnostics(&filter)?;
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].id, "first");
    let diagnostics = cost.take("school diagnostics").1;
    filter.retryable = Some(false);
    assert_eq!(repo.diagnostics(&filter)?[0].id, "second");
    cost.take("nonretryable");
    assert_eq!(repo.jobs()?, 1);
    let retry = cost.take("retryable count").1;
    assert!(usage < 500 && activity < 250 && diagnostics < 400 && retry < 250);
    Ok(())
}

#[test]
fn invitation_filter_reads_settings_once_per_nonempty_list() -> Result<()> {
    use edaya_platform::{domain::SchoolId, services::policies::active_schools};

    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(platform::SCHEMA).unwrap();
    let fixture: platform::InitialPlatform =
        serde_json::from_str(include_str!("../../fixtures/platform.json")).unwrap();
    fixture.initialize(&edaya_sqlite_native::Native(&db))?;
    let cost = Cost {
        target: Some("system_settings"),
        ..Cost::default()
    };
    let repo = PlatformStore::new(Meter(&db, &cost));

    for (label, inputs, expected) in [
        ("empty", vec![], vec![]),
        ("single", vec!["eden"], vec!["eden"]),
        (
            "mixed",
            ["other", "paused", "missing", "eden"].repeat(25),
            ["other", "missing", "eden"].repeat(25),
        ),
        ("repeated", vec!["eden"; 100], vec!["eden"; 100]),
    ] {
        let schools = inputs
            .iter()
            .map(|id| SchoolId::new(id))
            .collect::<Result<_>>()?;
        let active = active_schools(&repo, schools)?;
        assert_eq!(
            active.iter().map(SchoolId::as_str).collect::<Vec<_>>(),
            expected
        );
        let settings = cost.targeted.get();
        let tenants = cost.reads.get() - settings;
        let rows = cost.rows.get();
        let (reads, steps) = cost.take(label);
        eprintln!("{settings} settings reads, {tenants} tenant reads, {rows} rows");
        assert_eq!(settings, usize::from(!inputs.is_empty()));
        assert!(tenants <= inputs.len() && rows <= reads);
        // Allow up to 20 VM instructions for each indexed point lookup.
        assert!(steps <= 20 * reads as i32);
    }
    Ok(())
}
