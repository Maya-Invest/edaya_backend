//! Measure the actual repository statements, including repeated reads across the SQL bridge.
use super::{Cost, Meter};
use edaya_school::{
    domain::{
        ActorId, Kind, Profile, Result, SchoolId, SubjectId, notifications::delivery::Filter,
    },
    ports::{
        notifications::{Deliveries, InspectionStore, Notifications, Queue},
        read_models::SchoolChanges,
    },
};
use edaya_sqlite::{SCHEMA, Store};
use rusqlite::Connection;

#[test]
fn notification_reads_stay_bounded_with_history() -> Result<()> {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(SCHEMA).unwrap();
    db.execute_batch(r#"
        INSERT INTO school(slot,doc) VALUES(1,'{"id":"eden"}');
        WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<4000),
        stamps AS (
            SELECT n, strftime('%Y-%m-%dT%H:%M:%fZ','2026-01-01','+'||n||' seconds') AS stamp FROM seq
        )
        INSERT INTO message_deliveries(doc)
            SELECT json_object('id',printf('m%04d',n),'schoolId','eden','subjectId','owner',
                'recipientKind','guardian','recipientId','parent','title','Title','body','Body',
                'status',CASE WHEN n>3996 THEN 'sent' ELSE 'read' END,'createdAt',stamp,'updatedAt',stamp)
            FROM stamps;
        INSERT INTO school_changes(kind,resource) SELECT 'delivery',id FROM message_deliveries ORDER BY id LIMIT 16;
        INSERT INTO notification_outbox(delivery,next_attempt) SELECT id,created FROM message_deliveries;
    "#).unwrap();
    let profile = Profile {
        school_id: SchoolId::new("eden")?,
        subject_id: SubjectId::new("owner")?,
        actor_id: ActorId::new("parent")?,
        kind: Kind::Guardian,
        grants: vec![],
    };
    let cost = Cost::default();
    let repo = Store::open(Meter(&db, &cost), &profile.school_id)?;
    cost.take("open");
    let cursor = ("2026-01-01T00:01:00Z".parse().unwrap(), "m0060".into());
    let page = repo.inbox(&profile, 20, Some(cursor))?;
    assert_eq!(page.items[0].id, "m0059");
    assert_eq!(page.unread_count, 4);
    assert!(page.more);
    let inbox = cost.take("deep inbox page");
    assert_eq!(repo.next_delivery()?.unwrap().id, "m0001");
    let due = cost.take("next delivery");
    assert!(repo.pending_notices()?.is_empty());
    let pending = cost.take("pending notices");
    assert_eq!(repo.changes(&profile.school_id)?.unwrap().changes.len(), 16);
    let projection = cost.take("project 16 deliveries");
    let filter = Filter {
        school_id: Some(SchoolId::new("other")?),
        ..Default::default()
    };
    assert!(repo.scan(&filter, 0, 50)?.is_empty());
    let inspection = cost.take("school inspection with no matches");
    for filter in [
        Filter {
            recipient_id: Some(ActorId::new("absent")?),
            ..Default::default()
        },
        Filter {
            announcement_id: Some("absent".into()),
            ..Default::default()
        },
        Filter {
            event_key: Some("absent".into()),
            ..Default::default()
        },
        Filter {
            source_key: Some("absent".into()),
            ..Default::default()
        },
        Filter {
            recipient_kind: Some(Kind::Teacher),
            ..Default::default()
        },
        Filter {
            to: Some("2025-12-31T23:59:00Z".parse().unwrap()),
            ..Default::default()
        },
    ] {
        assert!(repo.scan(&filter, 0, 10)?.is_empty());
        let steps = cost.take("selective delivery inspection").1;
        assert!(steps < 250, "inspection {steps}");
    }

    assert!(inbox.1 < 3_000, "inbox {inbox:?}");
    assert!(due.1 < 500, "queue {due:?}");
    assert_eq!(pending.0, 1);
    assert_eq!(projection.0, 1);
    assert!(inspection.1 < 500, "inspection {inspection:?}");
    Ok(())
}

#[test]
fn targeted_claim_skips_delivered_history() -> Result<()> {
    use edaya_sqlite::{
        Sql,
        partition::{DeliveryScope, Key, NextDelivery, Partition},
    };
    use edaya_sqlite_native::Native;

    // Partition::open and the claim write to this disposable database.
    // Meter the actual SELECTs while applying the writes normally.
    struct Driver<'a>(Meter<'a>);
    impl Sql for Driver<'_> {
        fn documents(&self, sql: &str, args: &[&str]) -> Result<Vec<String>> {
            self.0.documents(sql, args)
        }
        fn execute(&self, sql: &str, args: &[&str]) -> Result<()> {
            Native(self.0.0).execute(sql, args)
        }
    }
    let conn = Connection::open_in_memory().unwrap();
    let source = Key::SchoolNotifications("s".into());
    conn.execute_batch(source.owner().schema()).unwrap();
    conn.execute_batch(r#"
        WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<10000)
        INSERT INTO object_outbox(event,destination,stream,generation,serial,correlation,payload,due,delivered)
        SELECT 'e'||n,'v1/{"school":"s"}','_rows',1,n,'c'||n,'[]',
            CASE WHEN n=10000 THEN 1 END, CASE WHEN n<10000 THEN 1 END FROM seq;
    "#).unwrap();
    let cost = Cost::default();
    let db = Driver(Meter(&conn, &cost));
    let partition = Partition::open(&db, &source)?;
    let target = DeliveryScope::Correlation("c10000".into());
    assert!(matches!(
        partition.next_delivery(2, &target)?,
        NextDelivery::Claimed(_)
    ));
    let (_, steps) = cost.take("claim with 9999 acknowledged predecessors");
    assert!(steps < 1500, "{steps} instructions");
    Ok(())
}
