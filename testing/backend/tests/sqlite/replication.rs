use super::*;
use edaya_school::domain::notifications::delivery;

#[edaya_foundation::scenario]
fn school_projection_survives_stale_ack_replay_and_retention() -> Result<()> {
    use edaya_platform::services::projections::ingest;
    use edaya_school::ports::{
        notifications::{Deliveries, DeliveryLookup},
        read_models::SchoolChanges,
    };
    use edaya_sqlite::platform::PlatformStore;
    let mut db = school();
    enroll(&mut db);
    let mut call = submission();
    call["entries"][0]["status"] = json!("absent");
    post(&mut db, SUBMIT, call)?;
    let school = SchoolId::new("eden")?;
    let r = Store::open(FixtureSql(&db), &school)?;
    let admin = platform_db();
    let platform = PlatformStore::new(FixtureSql(&admin));
    let at: Instant = "2026-09-02T12:00:00Z".parse().unwrap();
    assert!(r.seen(at)?);
    assert!(!r.seen(at)?);
    let first = r.changes(&school)?.unwrap();
    let seq = first.through;
    let stale = r.changes(&school)?.unwrap();
    let mut msg = r.messages(&school, None)?.pop().unwrap();
    delivery::mark_read(&mut msg, at);
    r.update_delivery(&msg)?;
    ingest(&platform, first, at)?;
    r.acknowledge(seq)?;
    assert_ne!(
        platform
            .delivery(&msg.summary.id)?
            .unwrap()
            .message
            .summary
            .status,
        delivery::Status::Read
    );
    let changes = r.changes(&school)?.unwrap();
    let seq = changes.through;
    ingest(&platform, changes, at)?;
    r.acknowledge(seq)?;
    ingest(&platform, stale, at)?;
    assert!(r.changes(&school)?.is_none());
    assert_eq!(
        platform
            .delivery(&msg.summary.id)?
            .unwrap()
            .message
            .summary
            .status,
        delivery::Status::Read
    );
    assert_eq!(count_rows(&admin, "delivery_summary"), 1);
    assert_eq!(count_rows(&admin, "daily_usage"), 1);
    db.execute_batch("UPDATE notification_outbox SET status='sent'")
        .unwrap();
    assert!(!r.expire_details(at)?);
    ingest(&platform, r.changes(&school)?.unwrap(), at)?;
    let copy = platform.delivery(&msg.summary.id)?.unwrap();
    assert!(copy.trail.is_none());
    assert_eq!(copy.message.summary.status, delivery::Status::Read);
    assert_eq!(
        count_rows(&admin, "delivery_summary WHERE summary_only=1"),
        1
    );
    Ok(())
}

#[edaya_foundation::scenario]
fn notification_projection_drains_more_than_one_transaction_page() {
    let mut db = school();
    enroll(&mut db);
    post(&mut db, SUBMIT, submission()).unwrap();
    edaya_foundation::atomic(&db, |tx| {
    tx.execute_batch("WITH RECURSIVE counter(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM counter WHERE i<130)
         INSERT INTO command_receipts(scope,digest,result) SELECT 'test:'||i,'digest','{}' FROM counter;
         INSERT INTO command_outbox(scope,event,resource) SELECT scope,'attendance.recorded','daily:a:2026-09-02'
         FROM command_receipts WHERE scope LIKE 'test:%';").unwrap();
    let repo = Store::open(FixtureSql(tx), &SchoolId::new("eden").unwrap()).unwrap();
    edaya_school::services::notifications::materialize(
        &repo,
        "2026-09-02T11:30:00Z".parse().unwrap(),
    )
    .unwrap();
    assert_eq!(tx.query_row("SELECT count(*) FROM command_outbox WHERE scope LIKE 'test:%' AND processed_at IS NOT NULL",[],|row|row.get::<_,i64>(0)).unwrap(),130);
    Ok(())
    }).unwrap();
}

#[edaya_foundation::scenario]
fn language_replication_respects_versions_later_memberships_and_unset() -> Result<()> {
    use edaya_platform::domain::projections::LanguageChange;
    use edaya_platform::{ports::LanguageQueue, services::projections::language};
    use edaya_school::domain::{communications::Locale, notifications::messaging::Language};
    use edaya_school::ports::communications::Communications;
    use edaya_sqlite::platform::PlatformStore;
    let admin = platform_db();
    let platform = PlatformStore::new(FixtureSql(&admin));
    let account = SubjectId::new("new-family")?;
    let change = |locale, version| LanguageChange {
        account_id: account.clone(),
        locale,
        version,
    };
    assert_eq!(
        language(
            &platform,
            &SubjectId::new("different")?,
            change(Some(Language::Fr), 1)
        ),
        Err(Error::Forbidden)
    );
    language(&platform, &account, change(Some(Language::Fr), 1))?;
    assert!(platform.pending_language()?.is_none());
    admin
        .execute(
            "INSERT INTO membership_index(subject,school) VALUES('new-family','eden')",
            [],
        )
        .unwrap();
    let (eden, stale) = platform.pending_language()?.unwrap();
    language(&platform, &account, change(Some(Language::En), 2))?;
    platform.acknowledged_language(&eden, &stale)?;
    let (id, fresh) = platform.pending_language()?.unwrap();
    assert_eq!(fresh.version, 2);
    let db = school();
    let repo = Store::open(FixtureSql(&db), &id)?;
    language(&repo, &account, fresh)?;
    language(&repo, &account, stale)?;
    assert!(matches!(repo.preferred_locale(&account)?, Some(Locale::En)));
    language(&platform, &account, change(None, 3))?;
    let (id, reset) = platform.pending_language()?.unwrap();
    platform.acknowledged_language(&id, &reset)?;
    language(&repo, &account, reset)?;
    assert!(repo.preferred_locale(&account)?.is_none());
    assert!(platform.pending_language()?.is_none());
    Ok(())
}

#[edaya_foundation::scenario]
fn missing_delivery_prevents_acknowledging_the_change_batch() -> Result<()> {
    use edaya_school::ports::read_models::SchoolChanges;
    let db = school();
    let school = SchoolId::new("eden")?;
    let repo = Store::open(FixtureSql(&db), &school)?;
    repo.seen("2026-09-02T12:00:00Z".parse().unwrap())?;
    db.execute(
        "INSERT INTO school_changes(kind, resource) VALUES('delivery', 'missing')",
        [],
    )
    .unwrap();
    assert!(matches!(repo.changes(&school), Err(Error::Storage)));
    assert!(count_rows(&db, "school_changes") >= 2);
    Ok(())
}

#[edaya_foundation::scenario]
fn import_rebuild_retries_from_the_last_committed_school_version() -> Result<()> {
    use edaya_foundation::atomic;
    use edaya_school::ports::people::Registry;
    use edaya_sqlite::partition::{Key, Lease, Partition};

    let key = Key::School("eden".into());
    let target = Key::SchoolFinance("eden".into());
    let source = school();
    source.execute_batch(key.owner().schema()).unwrap();
    let replica = Database::open_in_memory().unwrap();
    replica.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
    replica.execute_batch(target.owner().schema()).unwrap();
    let school_id = SchoolId::new("eden")?;
    let student_id = StudentId::new("s1")?;
    let import = |name: &str| {
        atomic(&source, |tx| {
            let store = Store::open(FixtureSql(tx), &school_id)?;
            let mut student = store.registered_student(&student_id)?.unwrap();
            student.last_name = name.into();
            store.update_student(&student)?;
            Partition::open(&FixtureSql(tx), &key)?.imported()
        })
    };
    let subscribe = |initial, base: &Value| {
        atomic(&source, |tx| {
            Partition::open(&FixtureSql(tx), &key)?
                .subscribe_school(&target, initial, base, 0)?
                .ok_or(Error::Storage)
        })
    };
    let install = |reply: &Lease| {
        atomic(&replica, |tx| {
            let driver = FixtureSql(tx);
            let owner = Partition::open(&driver, &target)?;
            // Persist the lease marker and its references in one host transaction.
            let marker = Lease {
                ticket: reply.ticket.clone(),
                payload: json!(true),
            };
            assert!(owner.install(&marker, 0)?);
            owner.install_school(&reply.payload)
        })
    };
    let check = |reply: &Lease, name: &str, generation| {
        let driver = FixtureSql(&replica);
        let owner = Partition::open(&driver, &target)?;
        let store = Store::open(&driver, &school_id)?;
        assert_eq!(
            store.registered_student(&student_id)?.unwrap().last_name,
            name
        );
        owner.check(&reply.ticket, 0)?;
        assert_eq!(owner.versions()?, reply.payload["versions"]);
        assert_eq!(reply.payload["versions"]["_import"], generation);
        assert!(!owner.pending_changes()?);
        Ok(())
    };

    import("First")?;
    let initial = subscribe(true, &json!({}))?;
    install(&initial)?;
    check(&initial, "First", 1)?;

    import("Second")?;
    let mismatch = subscribe(false, &json!({"_import": 99}))?;
    assert_eq!(install(&mismatch), Err(Error::Forbidden));
    check(&initial, "First", 1)?;

    let rebuild = subscribe(false, &initial.payload["versions"])?;
    assert_eq!(rebuild.payload["rebuild"], true);
    // Only fail once the replacement is visible inside the transaction.
    replica
        .execute_batch(
            "CREATE TRIGGER stop_version BEFORE INSERT ON object_versions
         WHEN NEW.resource='_import' AND EXISTS (
            SELECT 1 FROM students WHERE id='s1' AND doc->>'$.lastName'='Second')
         BEGIN SELECT RAISE(ABORT,'version unavailable'); END;",
        )
        .unwrap();
    assert_eq!(install(&rebuild), Err(Error::Storage));
    check(&initial, "First", 1)?;
    replica.execute_batch("DROP TRIGGER stop_version").unwrap();
    install(&rebuild)?;
    assert_eq!(install(&rebuild), Err(Error::Forbidden));
    check(&rebuild, "Second", 2)?;

    import("Third")?;
    let later = subscribe(false, &rebuild.payload["versions"])?;
    install(&later)?;
    check(&later, "Third", 3)
}
