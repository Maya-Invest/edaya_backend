use super::*;

#[edaya_foundation::scenario]
fn contact_proofs_are_bounded_by_profile_time_and_attempts() {
    use edaya_school::domain::notifications::messaging::*;
    use edaya_school::ports::notifications::Messaging;
    let db = platform_db();
    let platform = edaya_sqlite::platform::PlatformStore::new(FixtureSql(&db));
    let store = platform.messaging();
    let start = "2026-10-01T00:00:00Z".parse::<Instant>().unwrap();
    let scope = |school: &str| Account {
        kind: Kind::Guardian,
        school_id: SchoolId::new(school).unwrap(),
        subject_id: SubjectId::new("owner").unwrap(),
        profile_id: ActorId::new("guardian-id").unwrap(),
    };
    let reserve = |school: &str, second: i64| {
        store
            .reserve(
                &scope(school),
                Start {
                    kind: Medium::Email,
                    value: "school@example.test".into(),
                    locale: Language::Fr,
                },
                start + chrono::Duration::seconds(second),
            )
            .unwrap()
    };
    let confirm = |school: &str, c: &Challenge, code: &str, second: i64| {
        store
            .confirm(
                &scope(school),
                Confirm {
                    challenge: c.challenge.clone(),
                    code: code.into(),
                },
                start + chrono::Duration::seconds(second),
            )
            .unwrap()
    };
    let first = reserve("eden", 0).unwrap();
    assert!(reserve("other", 60).is_none());
    assert!(confirm("other", &first, &first.code, 1).is_none());
    let wrong = if first.code == "999999" {
        "999998"
    } else {
        "999999"
    };
    for i in 1..=5 {
        assert!(confirm("eden", &first, wrong, i).is_none())
    }
    assert!(confirm("eden", &first, &first.code, 10).is_none());
    let next = reserve("eden", 61).unwrap();
    assert!(confirm("eden", &next, &next.code, 361).is_none());
    let previous = reserve("eden", 362).unwrap();
    let latest = reserve("eden", 423).unwrap();
    assert!(confirm("eden", &previous, &previous.code, 424).is_none());
    assert!(confirm("eden", &latest, &latest.code, 424).is_some());
    assert!(confirm("eden", &latest, &latest.code, 425).is_none());
    assert!(reserve("eden", 484).is_some());
    assert!(reserve("other", 545).is_none());
    assert!(reserve("other", 3601).is_some());
}

#[edaya_foundation::scenario]
fn device_rotation_replaces_only_one_installation() {
    let db = school();
    let register = |id: &str, token: &str| {
        family_read(
            &db,
            "commands/register-push-device",
            json!({"appId":"guardian","installationId":id,"token":token}),
            "y1",
        )
        .unwrap()
    };
    register("device-a", "old");
    register("device-b", "second");
    register("device-a", " rotated ");
    let tokens = || {
        db.query_row("SELECT group_concat(token,',' ORDER BY installation) FROM push_devices WHERE subject='owner' AND provider='fcm' AND app='guardian' AND profile='guardian-id'",[],|row|row.get::<_,String>(0)).unwrap()
    };
    assert_eq!(tokens(), "rotated,second");
    for _ in 0..2 {
        family_read(
            &db,
            "commands/unregister-push-device",
            json!({"appId":"guardian","installationId":"device-a"}),
            "y1",
        )
        .unwrap();
    }
    assert_eq!(tokens(), "second");
}

#[edaya_foundation::scenario]
fn integration_secrets_stay_out_of_storage_and_rotation_is_atomic() {
    let mut db = platform_db();
    let command = json!({"requestId":"new","schoolId":"eden","clientId":"sync","accessClass":"read","actionScopes":["STUDENT_READ"],"expiresAt":null});
    let created = platform_call(&db, "auditor", "integrations/create", command.clone()).unwrap();
    let id = created["id"].as_str().unwrap();
    let secret = created["apiKey"].as_str().unwrap();
    let stored = |db: &Database| {
        db.query_row(
            "SELECT key_hash,doc FROM integrations WHERE id=?",
            [id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .unwrap()
    };
    let before = stored(&db);
    assert_eq!(before.0.len(), 64);
    assert!(!before.1.contains(secret));
    let receipt: String = db
        .query_row(
            "SELECT result FROM administration_changes WHERE command='platform.integration.create'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&receipt).unwrap(),
        json!({"id":id})
    );
    assert!(matches!(
        platform_call(&db, "auditor", "integrations/create", command),
        Err(Error::Conflict("SECRET_ALREADY_DISPLAYED", _))
    ));
    db.execute_batch("CREATE TEMP TRIGGER abort_rotation BEFORE INSERT ON platform_audit BEGIN SELECT RAISE(ABORT,'audit unavailable'); END;").unwrap();
    let rotate = |db: &mut Database| -> Result<Value> {
        edaya_foundation::atomic(db, |tx| {
            let result = platform_call(
                tx,
                "auditor",
                "integrations/rotate",
                json!({"id":id,"revision":1,"reason":"Routine rotation","requestId":"rotate"}),
            )?;
            Ok(result)
        })
    };
    assert!(matches!(rotate(&mut db), Err(Error::Storage)));
    assert_eq!(before, stored(&db));
    db.execute_batch("DROP TRIGGER abort_rotation").unwrap();
    let after = rotate(&mut db).unwrap();
    assert_ne!(secret, after["apiKey"]);
    assert_ne!(before.0, stored(&db).0);
}
