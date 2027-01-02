//! Each address gets an independent SQLite connection. Reopen the on-disk
//! files at failure boundaries to rule out accidental in-memory coordination.
use edaya_sqlite::partition::{Decision, Key, Outcome, Partition};
use edaya_sqlite_native::Native;
use rusqlite::Connection;
use serde_json::json;
use std::collections::BTreeSet;

#[path = "partitions/snapshot_costs.rs"]
mod snapshot_costs;

fn db(key: &Key) -> Connection {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(key.owner().schema()).unwrap();
    db
}
fn pair() -> (Key, Key) {
    (
        Key::School("s".into()),
        Key::SchoolYear("s".into(), "2026".into()),
    )
}

#[test]
fn ten_isolated_owners_reopen_with_indexes_and_local_views() {
    let cases = [
        (Key::Platform, "operators"),
        (Key::Account("a".into()), "identity_rows"),
        (
            Key::Identifier("email".into(), "0".repeat(64)),
            "identity_rows",
        ),
        (Key::School("s".into()), "enrollments"),
        (
            Key::SchoolYear("s".into(), "2025".into()),
            "attendance_marks",
        ),
        (Key::SchoolYear("s".into(), "2026".into()), "lessons"),
        (Key::SchoolFinance("s".into()), "fee_accounts"),
        (Key::SchoolAnalytics("s".into()), "dashboard_grading"),
        (Key::SchoolNotifications("s".into()), "push_devices"),
        (
            Key::Conversation("s".into(), "c".into()),
            "conversation_notes",
        ),
        (
            Key::DeliveryLimiter("email".into(), "shared".into()),
            "provider_slots",
        ),
    ];
    let mut bindings = BTreeSet::new();
    for (key, table) in cases {
        bindings.insert(key.owner().binding());
        assert_eq!(key, Key::parse(&key.name()).unwrap());
        let conn = db(&key);
        let driver = Native(&conn);
        let store = Partition::open(&driver, &key).unwrap();
        assert!(store.decision("a").unwrap().is_none());
        store.prepare("a", "hash", &json!({})).unwrap();
        conn.execute_batch(key.owner().schema()).unwrap();
        assert!(
            Partition::open(&driver, &key)
                .unwrap()
                .decision("a")
                .unwrap()
                .is_some()
        );
        assert!(Partition::open(&driver, &Key::Account("foreign".into())).is_err());
        conn.prepare(&format!("SELECT * FROM {table}")).unwrap();
        let mut q = conn
            .prepare("SELECT name FROM sqlite_master WHERE type='view'")
            .unwrap();
        for name in q.query_map([], |r| r.get::<_, String>(0)).unwrap() {
            conn.prepare(&format!("SELECT * FROM {}", name.unwrap()))
                .unwrap();
        }
        assert!(
            !conn
                .prepare("PRAGMA foreign_key_check")
                .unwrap()
                .exists([])
                .unwrap()
        );
        let plan:String=conn.query_row("EXPLAIN QUERY PLAN SELECT event FROM object_outbox WHERE due<=0 ORDER BY due,event LIMIT 1",[],|r|r.get(3)).unwrap();
        assert!(plan.contains("object_due"), "{plan}");
        if key.owner().binding() != "SCHOOL_FINANCE" {
            assert!(conn.prepare("SELECT * FROM fee_payments").is_err());
        }
        if key == Key::Platform {
            for table in [
                "profile_preferences",
                "contact_challenges",
                "provider_slots",
            ] {
                assert!(conn.prepare(&format!("SELECT * FROM {table}")).is_err());
            }
        }
        if key.owner().binding() == "ACCOUNTS" {
            conn.execute(
                "INSERT INTO account_languages(subject,locale,revision) VALUES('a','fr',1)",
                [],
            )
            .unwrap();
            conn.execute("INSERT INTO membership_index VALUES('a','s')", [])
                .unwrap();
            assert!(
                conn.prepare(
                    "SELECT 1 FROM language_outbox WHERE subject='a' AND school='s' AND revision=1"
                )
                .unwrap()
                .exists([])
                .unwrap()
            );
        }
    }
    assert_eq!(bindings.len(), 10);
    assert_ne!(
        Key::Conversation("a/b".into(), "c".into()).name(),
        Key::Conversation("a".into(), "b/c".into()).name()
    );
    assert!(Key::parse("v2/\"platform\"").is_err());
    assert!(
        Key::Identifier("email".into(), "person@example.com".into())
            .validate()
            .is_err()
    );
}

#[test]
fn gaps_replay_and_snapshot_replacement_never_reopen_stale_data() {
    let (from, to) = pair();
    let a = db(&from);
    let b = db(&to);
    let (src, dst) = (Native(&a), Native(&b));
    let src = Partition::open(&src, &from).unwrap();
    let dst = Partition::open(&dst, &to).unwrap();
    let grant = src
        .enqueue(&to, "policy", "g", "one", &json!({"teacher":true}), 10)
        .unwrap();
    let revoke = src
        .enqueue(&to, "policy", "r", "two", &json!({"teacher":null}), 11)
        .unwrap();
    assert_eq!(
        src.enqueue(&to, "policy", "r", "two", &revoke.payload, 11)
            .unwrap(),
        revoke
    );
    assert!(
        src.enqueue(&to, "policy", "r", "two", &grant.payload, 11)
            .is_err()
    );
    assert_eq!(dst.receive(&revoke).unwrap(), Outcome::Gap(1));
    assert_eq!(dst.receive(&grant).unwrap(), Outcome::Applied);
    assert!(dst.view(&from, "policy", "teacher").is_err());
    assert_eq!(dst.receive(&revoke).unwrap(), Outcome::Applied);
    assert_eq!(dst.receive(&grant).unwrap(), Outcome::Duplicate);
    assert!(dst.view(&from, "policy", "teacher").unwrap().is_none());
    let mut invalid = grant.clone();
    invalid.payload = json!({"forged":true});
    assert!(dst.receive(&invalid).is_err());
    invalid.source = Key::School("another".into());
    assert!(dst.receive(&invalid).is_err());
    assert!(dst.snapshot(&from, "policy", 1, 1, &grant.payload).is_err());
    dst.snapshot(&from, "policy", 2, 0, &json!({"owner":true}))
        .unwrap();
    assert_eq!(dst.receive(&grant).unwrap(), Outcome::Stale);
    assert_eq!(
        dst.view(&from, "policy", "owner").unwrap(),
        Some(json!(true))
    );
}

#[test]
fn interruptions_rollback_receipts_and_stale_acks_cannot_consume_new_work() {
    let (from, to) = pair();
    let path = std::env::temp_dir().join(format!("edaya-{}.sqlite", edaya_sqlite::generate_id()));
    let reopen = || {
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(from.owner().schema()).unwrap();
        conn
    };
    let publish = |db: &Connection| {
        let driver = Native(db);
        let store = Partition::open(&driver, &from).unwrap();
        store.prepare("op", "digest", &json!({"at":1})).unwrap();
        store.fence("teacher", 1, "op").unwrap();
        store
            .enqueue(&to, "grants", "event", "op", &json!({"value":1}), 10)
            .unwrap()
    };
    {
        let mut conn = reopen();
        let tx = conn.transaction().unwrap();
        publish(&tx);
        // Simulate loss before source commit.
    }
    let event = {
        let mut conn = reopen();
        let tx = conn.transaction().unwrap();
        let driver = Native(&tx);
        let store = Partition::open(&driver, &from).unwrap();
        assert_eq!(store.deadline().unwrap(), None);
        assert!(store.decision("op").unwrap().is_none());
        let event = publish(&tx);
        tx.commit().unwrap();
        event
    };
    let old = {
        let conn = reopen();
        let driver = Native(&conn);
        let store = Partition::open(&driver, &from).unwrap();
        assert!(store.authorize("teacher", 0).is_err());
        assert_eq!(store.deadline().unwrap(), Some(10));
        store.claim(10).unwrap().unwrap()
    };
    let mut dest = db(&to);
    {
        let tx = dest.transaction().unwrap();
        let driver = Native(&tx);
        let repo = Partition::open(&driver, &to).unwrap();
        assert_eq!(repo.receive(&event).unwrap(), Outcome::Applied);
        // Fail after writing data and cursor but before committing.
    }
    let driver = Native(&dest);
    let target = Partition::open(&driver, &to).unwrap();
    assert!(target.cursor(&from, "grants").unwrap().is_none());
    assert_eq!(target.receive(&event).unwrap(), Outcome::Applied);
    // Lose acknowledgement, expire the source lease and deliver again.
    {
        let conn = reopen();
        let driver = Native(&conn);
        let repo = Partition::open(&driver, &from).unwrap();
        assert!(repo.claim(11).unwrap().is_none());
        let new = repo.claim(30011).unwrap().unwrap();
        assert_ne!(new.claim, old.claim);
        repo.acknowledge(&old, 30012).unwrap();
        assert_eq!(repo.deadline().unwrap(), Some(60011));
        assert_eq!(target.receive(&new.event).unwrap(), Outcome::Duplicate);
        repo.retry(&new, 30012).unwrap();
        assert_eq!(repo.deadline().unwrap(), Some(31012));
        let retry = repo.claim(31012).unwrap().unwrap();
        repo.acknowledge(&retry, 31013).unwrap();
        repo.decide("op", "digest", Decision::Commit, &json!(1))
            .unwrap();
    }
    {
        let conn = reopen();
        let driver = Native(&conn);
        let repo = Partition::open(&driver, &from).unwrap();
        assert_eq!(repo.deadline().unwrap(), None);
        assert!(repo.authorize("teacher", 1).is_err());
        assert!(
            repo.decide("op", "digest", Decision::Abort, &json!(1))
                .is_err()
        );
        repo.release("teacher", 1, "op").unwrap();
        repo.fence("teacher", 2, "next").unwrap();
        assert!(repo.release("teacher", 1, "op").is_err());
        assert!(repo.authorize("teacher", 1).is_err());
        repo.release("teacher", 2, "next").unwrap();
        repo.authorize("teacher", 2).unwrap();
        repo.schedule("later", 50).unwrap();
        repo.schedule("earlier", 2).unwrap();
        repo.schedule("earlier", 60).unwrap();
        repo.complete("earlier", 60).unwrap();
        assert_eq!(repo.deadline().unwrap(), Some(2));
        repo.complete("earlier", 2).unwrap();
        assert_eq!(repo.deadline().unwrap(), Some(50));
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn leader_recovers_abandoned_claims_and_late_messages_cannot_reopen_them() {
    use edaya_sqlite::partition::Prepare;
    let a = Key::Account("claimant".into());
    let b = Key::Identifier("contact".into(), "a".repeat(64));
    let (first, second) = (db(&a), db(&b));
    let (x, y) = (Native(&first), Native(&second));
    let leader = Partition::open(&x, &a).unwrap();
    let peer = Partition::open(&y, &b).unwrap();
    let mut p = Prepare {
        id: "delayed".into(),
        owners: vec![a.clone(), b.clone()],
        deadline: 200,
        patch: json!({}),
    };
    assert!(leader.stage(&p, 1, |_, _| Ok(true)).unwrap());
    leader.recover(200).unwrap();
    let abort = leader.claim(200).unwrap().unwrap();
    assert!(!leader.acknowledged(&p.id).unwrap());
    assert_eq!(
        peer.deliver_decision(&abort.event, |_, _| panic!())
            .unwrap(),
        Outcome::Applied
    );
    assert!(!peer.stage(&p, 150, |_, _| Ok(true)).unwrap());
    assert!(peer.available().unwrap());
    assert!(!leader.finish(&p.id, true, 201, |_, _| panic!()).unwrap());
    leader.acknowledge(&abort, 201).unwrap();
    assert!(leader.acknowledged(&p.id).unwrap());
    p.id = "winner".into();
    p.deadline = 500;
    for repo in [&leader, &peer] {
        assert!(repo.stage(&p, 300, |_, _| Ok(true)).unwrap());
        assert!(!repo.available().unwrap());
        let mut race = p.clone();
        race.id = "loser".into();
        assert!(!repo.stage(&race, 301, |_, _| Ok(true)).unwrap());
    }
    assert!(leader.finish(&p.id, true, 302, |_, _| Ok(())).unwrap());
    peer.recover(700).unwrap();
    assert!(!peer.available().unwrap());
    let commit = leader.claim(700).unwrap().unwrap();
    assert_eq!(
        peer.deliver_decision(&commit.event, |_, _| Ok(())).unwrap(),
        Outcome::Applied
    );
    assert_eq!(
        peer.deliver_decision(&commit.event, |_, _| panic!())
            .unwrap(),
        Outcome::Duplicate
    );
    assert!(peer.available().unwrap());
    leader.acknowledge(&commit, 702).unwrap();
    assert!(leader.acknowledged(&p.id).unwrap());
}

#[test]
fn revoked_leases_reject_late_snapshots_and_only_the_current_ack_releases_a_reader() {
    use edaya_sqlite::partition::Lease;
    let platform = Key::Platform;
    let account = Key::Account("alice".into());
    let (origin, reader) = (db(&platform), db(&account));
    let (x, y) = (Native(&origin), Native(&reader));
    let (p, q) = (
        Partition::open(&x, &platform).unwrap(),
        Partition::open(&y, &account).unwrap(),
    );
    let subscribe = |t| Lease {
        ticket: p.subscribe(&account, "memberships", "alice", t).unwrap(),
        payload: json!(["school"]),
    };
    let first = subscribe(1);
    assert!(q.install(&first, 1).unwrap());
    let in_flight = subscribe(2);
    origin
        .execute_batch("BEGIN; INSERT INTO membership_index VALUES('alice','school');")
        .unwrap();
    let revoked = p.changes(3).unwrap();
    origin.execute_batch("ROLLBACK").unwrap();
    assert_eq!(revoked, vec![in_flight.ticket.clone()]);
    q.invalidate(&revoked[0]).unwrap();
    assert!(q.check(&first.ticket, 4).is_err());
    assert!(!q.install(&in_flight, 4).unwrap());
    let fresh = subscribe(5);
    p.forget(&revoked[0]).unwrap();
    assert!(q.install(&fresh, 6).unwrap());
    q.invalidate(&revoked[0]).unwrap();
    q.check(&fresh.ticket, 7).unwrap();
    origin
        .execute_batch("INSERT INTO membership_index VALUES('alice','school')")
        .unwrap();
    assert_eq!(p.changes(8).unwrap(), vec![fresh.ticket.clone()]);
    assert!(q.check(&fresh.ticket, 290_005).is_err());
    assert_eq!(p.changes(290_005).unwrap(), vec![fresh.ticket.clone()]);
    assert!(q.check(&fresh.ticket, 300_005).is_err());
    assert!(p.changes(300_005).unwrap().is_empty());
}

#[test]
fn analytics_refresh_tracks_delivery_updates_and_removals_without_resetting_dispatch() {
    use edaya_sqlite::{InitialSchool, Sql, partition::WATCH};
    let school = Key::School("eden".into());
    let source = db(&school);
    source
        .execute_batch(edaya_sqlite::partition::SCHOOL_PROJECTIONS)
        .unwrap();
    source.execute_batch(WATCH).unwrap();
    let native = Native(&source);
    let seeds: Vec<InitialSchool> =
        serde_json::from_str(include_str!("../fixtures/schools.json")).unwrap();
    seeds[0].initialize(&native).unwrap();
    let origin = Partition::open(&native, &school).unwrap();
    let delivery = json!({"id":"notice","schoolId":"eden","subjectId":"owner","createdAt":"2026-01-01T00:00:00Z"});
    native
        .execute(
            "INSERT INTO message_deliveries(doc) VALUES(?)",
            &[&delivery.to_string()],
        )
        .unwrap();
    let mirror = Key::SchoolAnalytics("eden".into());
    let sender = Key::SchoolNotifications("eden".into());
    let (a, b) = (db(&mirror), db(&sender));
    let (x, y) = (Native(&a), Native(&b));
    let analytics = Partition::open(&x, &mirror).unwrap();
    let dispatch = Partition::open(&y, &sender).unwrap();
    let refresh = |repo: &Partition<'_, Native<'_>>| {
        let snapshot = origin
            .snapshot_since(
                repo.key,
                !repo.initialized().unwrap(),
                &repo.versions().unwrap(),
            )
            .unwrap();
        repo.install_school(&snapshot).unwrap();
    };
    refresh(&analytics);
    refresh(&dispatch);
    y.execute(
        "UPDATE message_deliveries SET trail='[1]' WHERE id='notice'",
        &[],
    )
    .unwrap();
    native
        .execute(
            "UPDATE message_deliveries SET trail='[2]' WHERE id='notice'",
            &[],
        )
        .unwrap();
    let trail = "SELECT coalesce(trail, '[]') AS doc FROM message_deliveries WHERE id='notice'";
    refresh(&analytics);
    refresh(&dispatch);
    assert_eq!(x.documents(trail, &[]).unwrap(), ["[2]"]);
    assert_eq!(y.documents(trail, &[]).unwrap(), ["[1]"]);
    native
        .execute("DELETE FROM message_deliveries WHERE id='notice'", &[])
        .unwrap();
    refresh(&analytics);
    refresh(&dispatch);
    assert!(x.documents(trail, &[]).unwrap().is_empty());
    assert_eq!(y.documents(trail, &[]).unwrap(), ["[1]"]);
}

#[test]
fn analytics_reads_at_the_school_only_while_an_import_is_running() {
    use edaya_sqlite::{
        InitialSchool, Sql,
        partition::{SCHOOL_PROJECTIONS, WATCH},
    };
    let school = Key::School("eden".into());
    let target = Key::SchoolAnalytics("eden".into());
    let db = db(&school);
    db.execute_batch(SCHOOL_PROJECTIONS).unwrap();
    db.execute_batch(WATCH).unwrap();
    let sql = Native(&db);
    let fixtures: Vec<InitialSchool> =
        serde_json::from_str(include_str!("../fixtures/schools.json")).unwrap();
    fixtures[0].initialize(&sql).unwrap();
    let source = Partition::open(&sql, &school).unwrap();
    let before = source
        .subscribe_school(&target, true, &json!(null), 100)
        .unwrap()
        .unwrap();
    let versions = &before.payload["versions"];
    sql.execute(
        "INSERT INTO import_batches(id,doc) VALUES('a',json_object('state','running'))",
        &[],
    )
    .unwrap();
    source.imported().unwrap();
    // The first commit still has to invalidate outstanding readers.
    let dirty = source.changes(101).unwrap();
    assert_eq!(dirty, [before.ticket]);
    source.forget(&dirty[0]).unwrap();
    for initial in [true, false] {
        assert!(
            source
                .subscribe_school(&target, initial, versions, 102)
                .unwrap()
                .is_none()
        );
    }
    assert!(
        source
            .subscribe_school(&Key::SchoolAnalytics("other".into()), false, versions, 102)
            .is_err()
    );
    assert!(
        source
            .subscribe_school(
                &Key::SchoolYear("eden".into(), "y1".into()),
                true,
                &json!(null),
                103
            )
            .unwrap()
            .is_some()
    );
    sql.execute(
        "UPDATE students SET doc=json_set(doc,'$.lastName','Imported') WHERE id='s1'",
        &[],
    )
    .unwrap();
    source.imported().unwrap();
    assert!(
        source
            .changes(104)
            .unwrap()
            .iter()
            .all(|ticket| ticket.target != target)
    );
    sql.execute(
        "UPDATE import_batches SET doc=json_object('state','completed')",
        &[],
    )
    .unwrap();
    let after = source
        .subscribe_school(&target, false, versions, 105)
        .unwrap()
        .unwrap();
    assert!(
        after.payload["tables"]["students"]
            .to_string()
            .contains("Imported")
    );
    assert_eq!(after.ticket.target, target);
}

#[test]
fn annual_roster_uses_the_grant_and_placement_visible_at_the_same_revision() {
    use edaya_school::domain::SchoolId;
    use edaya_sqlite::{InitialSchool, Sql, Store, partition::WATCH};
    let id = SchoolId::new("eden").unwrap();
    let key = Key::School("eden".into());
    let first = Key::SchoolYear("eden".into(), "y1".into());
    let second = Key::SchoolYear("eden".into(), "y2".into());
    let base = db(&key);
    base.execute_batch(edaya_sqlite::partition::SCHOOL_PROJECTIONS)
        .unwrap();
    base.execute_batch(WATCH).unwrap();
    let native = Native(&base);
    let fixtures: Vec<InitialSchool> =
        serde_json::from_str(include_str!("../fixtures/schools.json")).unwrap();
    fixtures[0].initialize(&native).unwrap();
    let origin = Partition::open(&native, &key).unwrap();
    let (a, b) = (db(&first), db(&second));
    let (x, y) = (Native(&a), Native(&b));
    let at = "2026-10-01T12:00:00Z".parse().unwrap();
    let platform = db(&Key::Platform);
    let directory: edaya_sqlite::platform::InitialPlatform =
        serde_json::from_str(include_str!("../fixtures/platform.json")).unwrap();
    directory.initialize(&Native(&platform)).unwrap();
    let policy = edaya_platform::services::policies::published_policy(
        &edaya_sqlite::platform::PlatformStore::new(Native(&platform)),
        &id,
    )
    .unwrap();
    let invoke = |db: &Native<'_>, path: &str, body: serde_json::Value| {
        let req = serde_json::from_value(json!({
            "method":"POST","path":format!("/core/{path}"),"body":body,
            "principal":{"subject":"owner","assurance":"verified"},
            "actor":"staff-id","kind":"staff","school":"eden","policy":policy
        }))
        .unwrap();
        edaya_http::dispatch(&Store::open(db, &id).unwrap(), req, at)
    };
    let roster = |db: &Native<'_>| {
        invoke(
            db,
            "queries/get-attendance-roster",
            json!({"classGroupId":"a"}),
        )
    };
    let year = Partition::open(&x, &first).unwrap();
    let other = Partition::open(&y, &second).unwrap();
    year.install_school(&origin.school_snapshot(&first, true).unwrap())
        .unwrap();
    other
        .install_school(&origin.school_snapshot(&second, true).unwrap())
        .unwrap();
    assert_eq!(roster(&x).unwrap(), roster(&native).unwrap());
    assert!(
        y.documents("SELECT id AS doc FROM classes WHERE id='a'", &[])
            .unwrap()
            .is_empty()
    );
    let ticket = origin.subscribe(&first, "school", "eden", 0).unwrap();
    invoke(
        &native,
        "commands/enroll-student",
        json!({"studentId":"s1","classGroupId":"a","id":"e1","enrolledAt":"2026-09-01T00:00:00Z"}),
    )
    .unwrap();
    assert_eq!(origin.changes(1).unwrap(), vec![ticket]);
    let updated = origin.school_snapshot(&first, false).unwrap();
    year.install_school(&updated).unwrap();
    assert_eq!(roster(&x).unwrap(), roster(&native).unwrap());
    let mut cmd = json!({"requestId":"att1","expectedVersion":0,"occurrence":{"kind":"daily","classGroupId":"a","date":"2026-09-02"},"entries":[{"status":"absent","studentId":"s1"}]});
    year.start_changes().unwrap();
    let draft = invoke(&x, "commands/save-attendance-draft", cmd.clone()).unwrap();
    year.publish_changes(1000).unwrap().unwrap();
    year.start_changes().unwrap();
    cmd["expectedVersion"] = draft["version"].clone();
    cmd["requestId"] = json!("att2");
    let submitted = invoke(&x, "commands/submit-attendance", cmd.clone()).unwrap();
    assert_eq!(
        submitted,
        invoke(&x, "commands/submit-attendance", cmd).unwrap()
    );
    year.publish_changes(1010).unwrap().unwrap();
    let detail = invoke(
        &x,
        "queries/get-attendance-sheet-detail",
        json!({"sheetId":submitted["id"]}),
    )
    .unwrap();
    assert!(!detail.is_null());
    // A refresh must not replace a write still waiting for its projection.
    assert!(year.install_school(&updated).is_err());
    assert_eq!(
        x.documents("SELECT id AS doc FROM attendance_marks", &[])
            .unwrap()
            .len(),
        1
    );
    assert!(
        y.documents("SELECT id AS doc FROM attendance_marks", &[])
            .unwrap()
            .is_empty()
    );
    assert!(
        native
            .documents("SELECT id AS doc FROM attendance_marks", &[])
            .unwrap()
            .is_empty()
    );
    for _ in 0..2 {
        let next = year.claim(2000).unwrap().unwrap();
        assert_eq!(
            origin.project_changes(&next.event).unwrap(),
            Outcome::Applied
        );
        assert_eq!(
            origin.project_changes(&next.event).unwrap(),
            Outcome::Duplicate
        );
        year.acknowledge(&next, 2000).unwrap();
    }
    assert_eq!(
        invoke(
            &native,
            "queries/get-attendance-sheet-detail",
            json!({"sheetId":submitted["id"]})
        )
        .unwrap(),
        detail
    );
    let analytics_key = Key::SchoolAnalytics("eden".into());
    let analytics_db = db(&analytics_key);
    let analytics_native = Native(&analytics_db);
    let analytics = Partition::open(&analytics_native, &analytics_key).unwrap();
    let snapshot = origin.school_snapshot(&analytics_key, true).unwrap();
    analytics.install_school(&snapshot).unwrap();
    let cursor = analytics.versions().unwrap();
    let delta = origin
        .snapshot_since(&analytics_key, false, &cursor)
        .unwrap();
    assert_eq!(delta["tables"], json!({}));
    native
        .execute(
            "UPDATE students SET doc=json_set(doc,'$.lastName','New name') WHERE id='s1'",
            &[],
        )
        .unwrap();
    let changed = origin
        .snapshot_since(&analytics_key, false, &cursor)
        .unwrap();
    assert_eq!(changed["tables"].as_object().unwrap().len(), 1);
    analytics.install_school(&changed).unwrap();
    assert!(analytics.install_school(&delta).is_err());
    assert_eq!(
        analytics_native
            .documents(
                "SELECT doc->>'$.lastName' AS doc FROM students WHERE id='s1'",
                &[]
            )
            .unwrap(),
        ["New name"]
    );
    // An approved group changes the generation. Receipts remain local and
    // the receiving year retains its already published attendance history.
    origin.imported().unwrap();
    let fresh = origin
        .snapshot_since(&first, false, &year.versions().unwrap())
        .unwrap();
    assert_eq!(fresh["rebuild"], true);
    year.install_school(&fresh).unwrap();
    let mut detail = detail;
    detail["students"][0]["lastName"] = json!("New name");
    assert_eq!(
        invoke(
            &x,
            "queries/get-attendance-sheet-detail",
            json!({"sheetId":submitted["id"]})
        )
        .unwrap(),
        detail
    );
}

/// A year created before it stored images already records their version, because
/// a reader copies every version it receives. Without a reset on wake it would
/// keep an empty table, and publishing would report a missing signature.
#[test]
fn a_reader_that_gains_a_table_loads_only_its_rows_on_the_next_refresh() {
    use edaya_sqlite::{
        InitialSchool, Sql,
        partition::{Lease, SCHOOL_PROJECTIONS, WATCH},
    };
    let (key, target) = (
        Key::School("eden".into()),
        Key::SchoolYear("eden".into(), "y1".into()),
    );
    let base = db(&key);
    base.execute_batch(SCHOOL_PROJECTIONS).unwrap();
    base.execute_batch(WATCH).unwrap();
    let source = Native(&base);
    let fixtures: Vec<InitialSchool> =
        serde_json::from_str(include_str!("../fixtures/schools.json")).unwrap();
    fixtures[0].initialize(&source).unwrap();
    let origin = Partition::open(&source, &key).unwrap();
    for (id, purpose) in [
        ("portrait", "student.portrait"),
        ("signature", "teacher.signature"),
        ("finished-pdf", "document.issuance"),
    ] {
        let doc = json!({"id":id,"purpose":purpose,"storageKey":id}).to_string();
        source
            .execute("INSERT INTO attachments(id,doc) VALUES(?,?)", &[id, &doc])
            .unwrap();
    }

    let replica = db(&target);
    let driver = Native(&replica);
    let year = Partition::open(&driver, &target).unwrap();
    let refresh = || {
        let initial = !year.initialized().unwrap();
        let mut lease = origin
            .subscribe_school(&target, initial, &year.versions().unwrap(), 0)
            .unwrap()
            .unwrap();
        let data = std::mem::replace(&mut lease.payload, json!(true));
        assert!(year.install(&lease as &Lease, 0).unwrap());
        year.install_school(&data).unwrap();
        let names: Vec<String> = data["tables"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        names
    };
    let leased = || year.lease(&key, "school", 0).unwrap().is_some();
    let images = || {
        driver
            .documents("SELECT id AS doc FROM attachments ORDER BY id", &[])
            .unwrap()
    };
    refresh();
    replica
        .execute_batch("DROP TABLE attachments; DROP TABLE detached_files;")
        .unwrap();
    let current = origin.versions().unwrap();
    assert_eq!(year.versions().unwrap(), current);
    assert!(leased());

    replica.execute_batch(target.owner().schema()).unwrap();
    assert!(!leased(), "a valid lease would hide the missing rows");
    assert_eq!(refresh(), ["attachments"]);
    assert_eq!(images(), ["portrait", "signature"]);
    assert_eq!(year.versions().unwrap(), current);

    // Later wakes keep the lease, the versions and the rows.
    replica.execute_batch(target.owner().schema()).unwrap();
    assert!(leased());
    assert_eq!(year.versions().unwrap(), current);
    assert_eq!(images(), ["portrait", "signature"]);
}

#[test]
fn quota_reservations_are_stable_across_retries_and_independent_per_provider() {
    let key = Key::DeliveryLimiter("email".into(), "primary".into());
    let other = Key::DeliveryLimiter("push".into(), "primary".into());
    let db1 = db(&key);
    let db2 = db(&other);
    let (d1, d2) = (Native(&db1), Native(&db2));
    let limiter = Partition::open(&d1, &key).unwrap();
    for (attempt, expected) in [
        ("otp", 1000),
        ("school", 1100),
        ("admin", 1200),
        ("school", 1100),
    ] {
        assert_eq!(limiter.slot(attempt, 1000, 10).unwrap(), expected);
    }
    assert_eq!(
        Partition::open(&d2, &other)
            .unwrap()
            .slot("push", 1000, 50)
            .unwrap(),
        1000
    );
    assert!(limiter.slot("", 1000, 10).is_err());
    assert!(limiter.slot("bad", 1000, 0).is_err());
    assert_eq!(
        Partition::open(&d1, &key)
            .unwrap()
            .slot("admin", 1000, 10)
            .unwrap(),
        1200
    );
}

#[test]
fn conversation_opening_is_scoped_to_the_same_actor_and_request() {
    let scope = ("guardian", "one", "start", "request");
    let a = Key::thread("s", &scope).unwrap();
    assert_eq!(a, Key::thread("s", &scope).unwrap());
    assert_ne!(a, Key::thread("t", &scope).unwrap());
    assert_ne!(
        a,
        Key::thread("s", &("guardian", "two", "start", "request")).unwrap()
    );
    let Key::Conversation(_, id) = a else {
        panic!()
    };
    assert_eq!(id.len(), 36);
}

#[test]
fn abandoned_imports_are_reclaimed_without_deleting_a_bound_revision() {
    let school = Key::School("eden".into());
    let conn = db(&school);
    let driver = Native(&conn);
    let repo = Partition::open(&driver, &school).unwrap();
    repo.reserve_import("batch", "interrupted", 1000).unwrap();
    repo.reserve_import("batch", "saved", 1500).unwrap();
    assert_eq!(repo.reclaim_import(2000).unwrap(), None);
    conn.execute(
        "INSERT INTO import_batches(id,doc) VALUES('batch','{}')",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO import_files(id,batch,doc) VALUES('saved','batch','{}')",
        [],
    )
    .unwrap();
    repo.finish_import("batch", "saved").unwrap();
    for _ in 0..2 {
        assert_eq!(
            repo.reclaim_import(4_000_000).unwrap(),
            Some(("batch".into(), "interrupted".into()))
        );
    }
    assert!(repo.finish_import("batch", "interrupted").is_err());
    repo.reclaimed_import("interrupted").unwrap();
    assert_eq!(repo.import_deadline().unwrap(), None);
}

#[test]
fn school_takeover_and_follow_up_refresh_only_the_current_year_discipline_state() {
    use edaya_sqlite::{InitialSchool, Sql, partition::WATCH};
    let school = Key::School("eden".into());
    let year = Key::SchoolYear("eden".into(), "y1".into());
    let other = Key::SchoolYear("eden".into(), "y2".into());
    let source = db(&school);
    source
        .execute_batch(edaya_sqlite::partition::SCHOOL_PROJECTIONS)
        .unwrap();
    source.execute_batch(WATCH).unwrap();
    let native = Native(&source);
    let seeds: Vec<InitialSchool> =
        serde_json::from_str(include_str!("../fixtures/schools.json")).unwrap();
    seeds[0].initialize(&native).unwrap();
    let origin = Partition::open(&native, &school).unwrap();
    let local = db(&year);
    let peer = Native(&local);
    let annual = Partition::open(&peer, &year).unwrap();
    let refresh = || {
        let snapshot = origin
            .snapshot_since(
                &year,
                !annual.initialized().unwrap(),
                &annual.versions().unwrap(),
            )
            .unwrap();
        annual.install_school(&snapshot).unwrap();
    };
    refresh();
    // A year-local record can have the same SQLite rowid as the incident.
    peer.execute("INSERT INTO teacher_workflow_states(doc) VALUES(json_object('workflow','logbook','targetId','keep'))", &[]).unwrap();
    native.execute("INSERT INTO incidents(doc) VALUES(json_object('id','case','classGroupId','a','reporterId','teacher-id','date','2026-11-10T09:15:00Z'))", &[]).unwrap();
    native.execute("INSERT INTO teacher_workflow_states(doc) VALUES(json_object('workflow','discipline','targetId','case','version',1))", &[]).unwrap();
    refresh();
    for action in ["taken_over", "follow_up"] {
        let ticket = origin.subscribe(&year, "school", "eden", 0).unwrap();
        let state = json!({"workflow":"discipline","targetId":"case","version":2,"locked":true,"action":action}).to_string();
        native.execute("UPDATE teacher_workflow_states SET doc=? WHERE workflow='discipline' AND target='case'", &[&state]).unwrap();
        assert_eq!(origin.changes(1).unwrap(), vec![ticket]);
        refresh();
        assert_eq!(peer.documents("SELECT doc FROM teacher_workflow_states WHERE workflow='discipline' AND target='case'", &[]).unwrap(), vec![state]);
    }
    assert_eq!(
        peer.documents(
            "SELECT target AS doc FROM teacher_workflow_states WHERE workflow='logbook'",
            &[]
        )
        .unwrap(),
        vec!["keep"]
    );
    let snapshot = origin.school_snapshot(&other, true).unwrap();
    assert!(
        !snapshot["tables"]["teacher_workflow_states"]
            .to_string()
            .contains("discipline")
    );
}

#[test]
fn thread_schema_and_recovery_exclude_the_school_roster() {
    let thread = Key::Conversation("s".into(), "one".into());
    let inbox = Key::SchoolNotifications("s".into());
    let conn = db(&inbox);
    let driver = Native(&conn);
    let source = Partition::open(&driver, &inbox).unwrap();
    for id in ["one", "two"] {
        let doc = json!({"id":id,"schoolId":"s","guardianId":"g","destination":"school","status":"resolved","updatedAt":"now","awaitingSince":"now"});
        conn.execute(
            "INSERT INTO conversations(doc,search) VALUES(?,'')",
            [doc.to_string()],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO conversation_reads VALUES(?,'guardian','g',1)",
            [id],
        )
        .unwrap();
    }
    let snapshot = source.school_snapshot(&thread, true).unwrap();
    assert_eq!(snapshot["tables"].as_object().unwrap().len(), 3);
    assert_eq!(
        snapshot["tables"]["conversations"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(snapshot["tables"]["conversation_reads"][0][1], "one");
    let local = db(&thread);
    let driver = Native(&local);
    let owner = Partition::open(&driver, &thread).unwrap();
    let other = Key::Conversation("s".into(), "two".into());
    let mut wrong = source.school_snapshot(&other, true).unwrap();
    wrong["target"] = json!(thread);
    local.execute_batch("BEGIN").unwrap();
    assert!(owner.install_school(&wrong).is_err());
    local.execute_batch("ROLLBACK").unwrap();
    let mut extra = snapshot.clone();
    extra["tables"]["students"] = json!([]);
    assert!(owner.install_school(&extra).is_err());
    owner.install_school(&snapshot).unwrap();
    assert!(owner.install_school(&snapshot).is_err());
    for table in [
        "school",
        "profiles",
        "students",
        "guardians",
        "enrollments",
        "subject_enrollments",
        "teacher_assignments",
        "message_deliveries",
    ] {
        assert!(
            local.prepare(&format!("SELECT * FROM {table}")).is_err(),
            "{table}"
        );
    }
}

#[test]
fn revocation_drains_overlapping_thread_actions_and_expires_abandoned_permits() {
    use edaya_sqlite::partition::Lease;
    let school = Key::School("s".into());
    let platform = Key::Platform;
    let target = Key::SchoolNotifications("s".into());
    let thread = Key::Conversation("s".into(), "one".into());
    let conn = db(&target);
    let driver = Native(&conn);
    let inbox = Partition::open(&driver, &target).unwrap();
    let lease = |key: &Key, scope: &str| {
        let conn = db(key);
        let ticket = Partition::open(&Native(&conn), key)
            .unwrap()
            .subscribe(&target, scope, "s", 0)
            .unwrap();
        assert!(
            inbox
                .install(
                    &Lease {
                        ticket: ticket.clone(),
                        payload: json!(true)
                    },
                    0
                )
                .unwrap()
        );
        ticket
    };
    let reference = lease(&school, "school");
    let policy = lease(&platform, "policy");
    let start = |key: &Key, at| inbox.begin_thread(key, "request", &policy, &reference, at);
    assert!(start(&Key::Conversation("other".into(), "one".into()), 1).is_err());
    let a = start(&thread, 1).unwrap();
    let b = start(&thread, 2).unwrap();
    assert_ne!(a.scope, b.scope);
    inbox.invalidate(&reference).unwrap();
    let watermark = inbox.subscription_watermark().unwrap();
    assert!(start(&thread, 3).is_err());
    inbox.forget(&b).unwrap();
    assert!(inbox.threads_pending(watermark, a.until - 1).unwrap());
    assert!(!inbox.threads_pending(watermark, a.until).unwrap());
}

#[test]
fn whatsapp_provider_history_survives_quota_cleanup_and_ignores_foreign_receipts() {
    use edaya_sqlite::partition::whatsapp::{Attempt, Command::*, Scope, Source, Update};
    let key = Key::DeliveryLimiter("whatsapp".into(), "primary".into());
    let db = db(&key);
    let driver = Native(&db);
    let repo = Partition::open(&driver, &key).unwrap();
    let scope = Scope {
        account: "a".into(),
        number: "b".into(),
    };
    let send = Attempt {
        reference: "ref".into(),
        recipient: "digest".into(),
        scope: scope.clone(),
        source: Source::Invitation("id".into()),
    };
    let receipt = |message: &str, recipient: &str, status: &str, timestamp| Update::Status {
        id: message.into(),
        recipient: recipient.into(),
        reference: Some("ref".into()),
        status: status.into(),
        timestamp,
    };
    let apply = |item| Apply {
        scope: scope.clone(),
        updates: vec![item],
    };
    let read = Inspect("ref".into());
    let day = 86_400;
    repo.whatsapp(Prepare(send), 0).unwrap();
    repo.whatsapp(apply(receipt("mid", "another", "read", day)), 1)
        .unwrap();
    assert!(repo.whatsapp(read.clone(), 1).unwrap()["provisional"].is_null());
    let delivered = receipt("mid", "digest", "delivered", day);
    assert_eq!(
        repo.whatsapp(apply(delivered.clone()), 1).unwrap()["retry"],
        true
    );
    let early = repo.whatsapp(read.clone(), 1).unwrap();
    assert_eq!(early["status"], "sending");
    assert!(early["id"].is_null());
    assert_eq!(early["provisional"]["id"], "mid");
    repo.whatsapp(apply(receipt("mid", "digest", "sent", day + 1)), 1)
        .unwrap();
    assert_eq!(
        repo.whatsapp(read.clone(), 1).unwrap()["provisional"]["status"],
        "delivered"
    );
    repo.whatsapp(apply(receipt("foreign", "digest", "read", day + 1)), 1)
        .unwrap();
    assert_eq!(repo.whatsapp(read.clone(), 1).unwrap()["ambiguous"], true);
    let pending = Update::Status {
        id: "mid".into(),
        recipient: "digest".into(),
        reference: None,
        status: "delivered".into(),
        timestamp: 1,
    };
    let review = Update::Review {
        name: "announce".into(),
        language: "fr".into(),
        status: "approved".into(),
        timestamp: 1,
    };
    let batch = Apply {
        scope: scope.clone(),
        updates: vec![pending, review],
    };
    assert_eq!(repo.whatsapp(batch.clone(), 1).unwrap()["retry"], true);
    assert_eq!(repo.whatsapp(batch, 61).unwrap()["retry"], false);
    assert_eq!(
        repo.whatsapp(Reviews("a".into()), 1).unwrap()[0]["status"],
        "approved"
    );
    repo.whatsapp(
        Accept {
            reference: "ref".into(),
            id: "mid".into(),
        },
        1,
    )
    .unwrap();
    let accepted = repo.whatsapp(read.clone(), 1).unwrap();
    assert!(accepted["provisional"].is_null());
    assert!(accepted["ambiguous"].is_null());
    repo.slot("a", day * 2 * 1000, 10).unwrap();
    for unmatched in [
        receipt("foreign", "digest", "read", day),
        receipt("mid", "another", "read", day),
    ] {
        repo.whatsapp(apply(unmatched), day).unwrap();
    }
    assert_eq!(
        repo.whatsapp(read.clone(), day).unwrap()["status"],
        "accepted"
    );
    for update in [
        delivered.clone(),
        delivered,
        receipt("mid", "digest", "read", day - 1),
        receipt("mid", "digest", "failed", day + 1),
    ] {
        repo.whatsapp(apply(update), day + 1).unwrap();
    }
    assert_eq!(
        repo.whatsapp(read.clone(), day + 1).unwrap()["status"],
        "delivered"
    );
    repo.whatsapp(
        Accept {
            reference: "ref".into(),
            id: "mid".into(),
        },
        day + 1,
    )
    .unwrap();
    assert!(
        repo.whatsapp(
            Accept {
                reference: "ref".into(),
                id: "wrong".into()
            },
            day + 1
        )
        .is_err()
    );
    assert_eq!(
        repo.whatsapp(read.clone(), day + 1).unwrap()["status"],
        "delivered"
    );
    assert!(repo.whatsapp(read, day * 31).unwrap().is_null());
}

#[test]
fn whatsapp_rejections_and_duplicate_pending_ids_never_bind_a_receipt() {
    use edaya_sqlite::partition::whatsapp::{Attempt, Command::*, Scope, Source, Update};
    let key = Key::DeliveryLimiter("whatsapp".into(), "primary".into());
    let db = db(&key);
    let driver = Native(&db);
    let repo = Partition::open(&driver, &key).unwrap();
    let scope = Scope {
        account: "a".into(),
        number: "b".into(),
    };
    let apply = |reference: Option<&str>| Apply {
        scope: scope.clone(),
        updates: vec![Update::Status {
            id: "mid".into(),
            recipient: "digest".into(),
            reference: reference.map(String::from),
            status: "read".into(),
            timestamp: 1,
        }],
    };
    let inspect = |r: &str| repo.whatsapp(Inspect(r.into()), 1).unwrap();
    for reference in ["first", "second"] {
        repo.whatsapp(
            Prepare(Attempt {
                scope: scope.clone(),
                reference: reference.into(),
                recipient: "digest".into(),
                source: Source::Invitation("id".into()),
            }),
            0,
        )
        .unwrap();
        assert_eq!(
            repo.whatsapp(apply(Some(reference)), 1).unwrap()["retry"],
            true
        );
    }
    for reference in ["first", "second"] {
        let attempt = inspect(reference);
        assert_eq!(attempt["ambiguous"], true);
        assert!(attempt["id"].is_null());
        repo.whatsapp(Reject(reference.into()), 1).unwrap();
        assert_eq!(inspect(reference)["status"], "rejected");
        assert!(inspect(reference)["provisional"].is_null());
        assert_eq!(
            repo.whatsapp(apply(Some(reference)), 1).unwrap()["retry"],
            false
        );
    }
    assert_eq!(repo.whatsapp(apply(None), 1).unwrap()["retry"], false);
}

#[test]
fn outbox_claims_stay_ordered_per_stream_and_do_not_block_independent_destinations() {
    let source = Key::SchoolNotifications("s".into());
    let school = Key::School("s".into());
    let other_stream = Key::Account("a".into());
    let conn = db(&source);
    let driver = Native(&conn);
    let repo = Partition::open(&driver, &source).unwrap();

    // Reverse lexicographical event IDs at the same timestamp must still claim in serial order.
    let first = repo
        .enqueue(
            &school,
            edaya_sqlite::partition::ROWS,
            "zzz-first",
            "zzz-first",
            &json!([]),
            100,
        )
        .unwrap();
    let second = repo
        .enqueue(
            &school,
            edaya_sqlite::partition::ROWS,
            "aaa-second",
            "aaa-second",
            &json!([]),
            100,
        )
        .unwrap();
    let independent = repo
        .enqueue(
            &other_stream,
            "notice",
            "mmm-other",
            "corr-other",
            &json!({"ok":true}),
            100,
        )
        .unwrap();
    assert_eq!(
        repo.latest_pending_change().unwrap().as_deref(),
        Some("aaa-second")
    );
    // Both head events (serial 1 on independent streams) are claimable, while serial 2 on
    // (school, _rows) must wait behind serial 1 even though its event ID sorts earlier.
    let claimed_other = repo.claim(100).unwrap().unwrap();
    assert_eq!(claimed_other.event.id, independent.id);
    let claimed_first = repo.claim(100).unwrap().unwrap();
    assert_eq!(claimed_first.event.id, first.id);
    assert!(repo.claim(100).unwrap().is_none());

    // Backing off serial 1 must not trigger an immediate deadline for blocked serial 2.
    repo.acknowledge(&claimed_other, 101).unwrap();
    repo.retry(&claimed_first, 101).unwrap();
    assert!(repo.claim(101).unwrap().is_none());
    assert_eq!(repo.deadline().unwrap(), Some(601));

    // Once serial 1 is delivered, serial 2 is immediately claimable.
    let retry_first = repo.claim(601).unwrap().unwrap();
    assert_eq!(retry_first.event.id, first.id);
    repo.acknowledge(&retry_first, 602).unwrap();
    let claimed_second = repo.claim(602).unwrap().unwrap();
    assert_eq!(claimed_second.event.id, second.id);
    repo.acknowledge(&claimed_second, 603).unwrap();
    assert_eq!(repo.latest_pending_change().unwrap(), None);
    assert!(repo.acknowledged("aaa-second").unwrap());
    assert_eq!(repo.deadline().unwrap(), None);
}

#[test]
fn foreground_delivery_only_waits_for_its_own_stream_heads() {
    use edaya_sqlite::partition::{DeliveryScope, NextDelivery, ROWS};
    let source = Key::SchoolNotifications("s".into());
    let school = Key::School("s".into());
    let conn = db(&source);
    let driver = Native(&conn);
    let repo = Partition::open(&driver, &source).unwrap();
    let other = Key::Account("other".into());
    repo.enqueue(&other, "notice", "elsewhere", "before", &json!([]), 1)
        .unwrap();
    for event in ["prior", "wanted", "later"] {
        repo.enqueue(&school, ROWS, event, event, &json!([]), 2)
            .unwrap();
    }
    let target = DeliveryScope::Correlation("wanted".into());
    let NextDelivery::Claimed(first) = repo.next_delivery(3, &target).unwrap() else {
        panic!()
    };
    assert_eq!(first.event.id, "prior");
    assert!(matches!(
        repo.next_delivery(4, &target).unwrap(),
        NextDelivery::InFlight
    ));
    repo.retry(&first, 5).unwrap();
    assert!(matches!(
        repo.next_delivery(6, &target).unwrap(),
        NextDelivery::Deferred
    ));
    let NextDelivery::Claimed(retry) = repo.next_delivery(505, &target).unwrap() else {
        panic!()
    };
    repo.acknowledge(&retry, 506).unwrap();
    let NextDelivery::Claimed(own) = repo.next_delivery(506, &target).unwrap() else {
        panic!()
    };
    assert_eq!(own.event.id, "wanted");
    repo.acknowledge(&own, 507).unwrap();
    assert!(matches!(
        repo.next_delivery(507, &target).unwrap(),
        NextDelivery::Empty
    ));
    let NextDelivery::Claimed(next) = repo.next_delivery(507, &DeliveryScope::Changes).unwrap()
    else {
        panic!()
    };
    assert_eq!(next.event.id, "later");
    assert_eq!(repo.claim(507).unwrap().unwrap().event.id, "elsewhere");
}

#[test]
fn failed_publication_reopens_with_only_the_committed_change() -> edaya_school::domain::Result<()> {
    use edaya_platform::{domain::projections::LanguageChange, services::projections::language};
    use edaya_school::{
        domain::{
            Error, SchoolId, SubjectId, communications::Locale, notifications::messaging::Language,
        },
        ports::communications::Communications,
    };
    use edaya_sqlite::Store;
    use edaya_sqlite_native::transaction;

    let key = Key::SchoolNotifications("eden".into());
    let school = SchoolId::new("eden")?;
    let account = SubjectId::new("staff")?;
    let path = std::env::temp_dir().join(format!("edaya-{}.sqlite", edaya_sqlite::generate_id()));
    let reopen = || Connection::open(&path).unwrap();
    let publish = |db: &mut Connection, version, locale| {
        transaction(db, |sql| {
            let changes = Partition::open(&sql, &key)?;
            changes.start_changes()?;
            language(
                &Store::open(&sql, &school)?,
                &account,
                LanguageChange {
                    account_id: account.clone(),
                    version,
                    locale: Some(locale),
                },
            )?;
            changes.publish_or_pending(100)
        })
    };
    let first = {
        let mut db = reopen();
        db.execute_batch(key.owner().schema()).unwrap();
        db.execute(
            "INSERT INTO school(slot,doc) VALUES(1,json_object('id','eden'))",
            [],
        )
        .unwrap();
        let first = publish(&mut db, 1, Language::Fr)?.unwrap();
        // Fail after the second envelope is queued, before the recorder is drained.
        db.execute_batch(
            "CREATE TEMP TRIGGER stop_drain BEFORE DELETE ON object_changes
             WHEN EXISTS (SELECT 1 FROM object_outbox WHERE stream='_rows' AND serial=2)
             BEGIN SELECT RAISE(ABORT,'interrupted publication'); END;",
        )
        .unwrap();
        assert_eq!(publish(&mut db, 2, Language::En), Err(Error::Storage));
        first
    };

    let second = {
        let mut db = reopen();
        let sql = Native(&db);
        let changes = Partition::open(&sql, &key)?;
        assert_eq!(changes.latest_pending_change()?.as_ref(), Some(&first));
        assert!(matches!(
            Store::open(&sql, &school)?.preferred_locale(&account)?,
            Some(Locale::Fr)
        ));
        let second = publish(&mut db, 2, Language::En)?.unwrap();
        assert_ne!(second, first);
        second
    };
    {
        let mut db = reopen();
        assert_eq!(publish(&mut db, 2, Language::En)?.as_ref(), Some(&second));
        transaction(&mut db, |sql| {
            let changes = Partition::open(&sql, &key)?;
            assert!(matches!(
                Store::open(&sql, &school)?.preferred_locale(&account)?,
                Some(Locale::En)
            ));
            for (id, serial, locale) in [(first, 1, "fr"), (second, 2, "en")] {
                let next = changes.claim(100)?.unwrap();
                assert_eq!(next.event.id, id);
                assert_eq!(next.event.serial, serial);
                assert_eq!(next.event.payload.as_array().unwrap().len(), 1);
                assert_eq!(next.event.payload[0][2], json!(["staff", locale, serial]));
                changes.acknowledge(&next, 100)?;
            }
            assert!(!changes.pending_changes()?);
            Ok(())
        })?;
    }
    std::fs::remove_file(path).unwrap();
    Ok(())
}
