use super::*;
use edaya_school::{
    domain::communications::conversation::{Query, Read, Scope},
    ports::communications::Threads,
};

#[edaya_foundation::scenario]
fn chat_replay_rechecks_relationships_and_late_failure_leaves_no_message() {
    let mut db = school();
    enroll(&mut db);
    let input = json!({"requestId":"family","destination":"teacher","studentId":"s1","teacherId":"teacher-id","body":"When?","subject":"Trip"});
    let start = |db: &mut Database| -> Result<Value> {
        edaya_foundation::atomic(db, |tx| {
            let value = family_read(tx, "commands/start-conversation", input.clone(), "y1")?;
            Ok(value)
        })
    };
    db.execute_batch("CREATE TEMP TRIGGER outbox_failure BEFORE INSERT ON command_outbox BEGIN SELECT RAISE(ABORT,'outbox failure'); END;").unwrap();
    assert!(matches!(start(&mut db), Err(Error::Storage)));
    let count = |db: &Database, table: &str| {
        db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| {
            r.get::<_, u32>(0)
        })
        .unwrap()
    };
    let tables = [
        "conversations",
        "conversation_notes",
        "command_outbox",
        "command_receipts",
        "command_audit",
    ];
    for table in tables {
        assert_eq!(count(&db, table), 0, "{table}");
    }
    db.execute_batch("DROP TRIGGER outbox_failure;").unwrap();
    let thread = start(&mut db).unwrap();
    assert_eq!(start(&mut db).unwrap(), thread);
    for table in tables {
        assert_eq!(count(&db, table), 1, "{table}");
    }
    let query = json!({"conversationId":thread["id"]});
    db.execute_batch("UPDATE teacher_assignments SET doc=json_set(doc,'$.status','ended');
        INSERT INTO teacher_assignments(doc) SELECT json_set(doc,'$.id','replacement','$.status','active') FROM teacher_assignments WHERE id='home-a';").unwrap();
    let teacher_read = |db: &Database| -> Result<Value> {
        let school = SchoolId::new("eden")?;
        let repo = Store::open(FixtureSql(db), &school)?;
        dispatch(
            &repo,
            SchoolRequest {
                policy: school_policy(),
                school,
                method: "POST".into(),
                path: "/core/queries/get-conversation".into(),
                principal: Principal {
                    subject: SubjectId::new("t-account")?,
                    assurance: Assurance::Verified,
                    teacher_scope: None,
                },
                actor: Some(ActorId::new("teacher-id")?),
                kind: Some(Kind::Teacher),
                year: Some(YearId::new("y1")?),
                body: query.clone(),
            },
            "2026-09-01T08:32:00Z".parse().unwrap(),
        )
    };
    assert!(matches!(teacher_read(&db), Err(Error::Forbidden)));
    let detail = family_read(&db, "queries/get-conversation", query.clone(), "y1").unwrap();
    assert_eq!(detail["conversation"]["allowedActions"]["reply"], false);
    db.execute_batch("DELETE FROM guardian_links WHERE student='s1';")
        .unwrap();
    assert!(matches!(start(&mut db), Err(Error::Forbidden)));
    assert!(matches!(
        family_read(&db, "queries/get-conversation", query, "y1"),
        Err(Error::Forbidden)
    ));
    assert_eq!(
        family_read(&db, "queries/list-conversations", json!({}), "y1").unwrap()["total"],
        0
    );
}

#[edaya_foundation::scenario]
fn totals_lists_and_details_share_the_same_role_and_relationship_checks() -> Result<()> {
    let db = curriculum_school();
    let stamp = "2026-09-01T08:30:00.000Z";
    for (id, destination, guardian) in [
        ("a", "school", "guardian-id"),
        ("b", "teacher", "guardian-id"),
        ("c", "school", "other-guardian"),
    ] {
        let mut thread = json!({
            "id":id,"schoolId":"eden","guardianId":guardian,"destination":destination,"studentId":"s1",
            "assignmentIds":["home-a"],"subject":"Trip","schoolName":"Eden","guardianName":"Family",
            "version":2,"status":"awaiting_guardian","lastSequence":2,"lastMessage":"Reply",
            "createdAt":stamp,"updatedAt":stamp,"awaitingSince":stamp,
        });
        if destination == "teacher" {
            thread["teacherId"] = json!("teacher-id");
        }
        db.execute(
            "INSERT INTO conversations(doc,search) VALUES(?,'trip')",
            [thread.to_string()],
        )
        .unwrap();
        for (sequence, author) in [(1, "guardian"), (2, "staff")] {
            let note = json!({"id":format!("{id}{sequence}"),"conversationId":id,"sequence":sequence,"authorKind":author});
            db.execute(
                "INSERT INTO conversation_notes(doc,search) VALUES(?,?)",
                [note.to_string(), format!("note-{id}")],
            )
            .unwrap();
        }
    }
    let guardian = profile(Kind::Guardian, "guardian-id", "owner")?;
    let teacher = profile(Kind::Teacher, "teacher-id", "t-account")?;
    let staff = profile(Kind::Staff, "staff-id", "owner")?;
    let student = profile(Kind::Student, "s1", "student")?;
    let repo = Store::open(FixtureSql(&db), &guardian.school_id)?;
    let check = |profile: &Profile, school, review, expected: &[&str], unread| -> Result<()> {
        let scope = Scope {
            profile,
            school,
            review,
            now: stamp.parse().unwrap(),
            reply: false,
        };
        let q = Query::default();
        let totals = repo.thread_totals(&scope, &q)?;
        assert_eq!(
            (totals.total, totals.unread),
            (expected.len() as u64, unread)
        );
        let rows = repo.threads(&scope, &q)?;
        assert_eq!(
            rows.iter()
                .map(|row| row.thread.id.as_str())
                .collect::<Vec<_>>(),
            expected
        );
        for id in ["a", "b", "c"] {
            assert_eq!(repo.thread(&scope, id)?.is_some(), expected.contains(&id));
        }
        let search = Query {
            search: Some("note-b".into()),
            ..Default::default()
        };
        assert_eq!(
            repo.thread_totals(&scope, &search)?.total,
            u64::from(expected.contains(&"b"))
        );
        Ok(())
    };
    check(&guardian, false, false, &["a", "b"], 2)?;
    check(&teacher, false, false, &["b"], 1)?;
    check(&staff, true, false, &["a", "c"], 2)?;
    check(&staff, false, true, &["b"], 1)?;
    check(&staff, true, true, &["a", "b", "c"], 3)?;
    check(&staff, false, false, &[], 0)?;
    check(&student, true, true, &[], 0)?;
    for through_sequence in [2, 1] {
        repo.mark(
            &guardian,
            &Read {
                conversation_id: "b".into(),
                through_sequence,
            },
        )?;
    }
    check(&guardian, false, false, &["a", "b"], 1)?;
    check(&teacher, false, false, &["b"], 1)?;
    db.execute_batch("UPDATE teacher_assignments SET doc=json_set(doc,'$.status','ended')")
        .unwrap();
    check(&teacher, false, false, &[], 0)?;
    check(&staff, false, true, &["b"], 1)?;
    db.execute_batch("DELETE FROM guardian_links WHERE guardian='guardian-id'")
        .unwrap();
    check(&guardian, false, false, &[], 0)?;
    Ok(())
}
