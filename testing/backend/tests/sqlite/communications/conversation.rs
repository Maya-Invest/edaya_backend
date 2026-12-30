use super::*;

use edaya_school::{
    domain::communications::conversation::{Query, Read, Scope},
    ports::communications::Threads,
};

mod permits;

fn start_trip(db: &Database) -> Result<Value> {
    edaya_foundation::atomic(db, |tx| {
        family_read(
            tx,
            "commands/start-conversation",
            json!({
                "requestId":"family","destination":"teacher","studentId":"s1",
                "teacherId":"teacher-id","body":"When?","subject":"Trip"
            }),
            "y1",
        )
    })
}

#[edaya_foundation::scenario]
fn chat_replay_rechecks_relationships_and_late_failure_leaves_no_message() {
    let mut db = school();
    enroll(&mut db);
    db.execute_batch("CREATE TEMP TRIGGER outbox_failure BEFORE INSERT ON command_outbox BEGIN SELECT RAISE(ABORT,'outbox failure'); END;").unwrap();
    assert!(matches!(start_trip(&db), Err(Error::Storage)));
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
    let thread = start_trip(&db).unwrap();
    assert_eq!(start_trip(&db).unwrap(), thread);
    for table in tables {
        assert_eq!(count(&db, table), 1, "{table}");
    }
    let query = json!({"conversationId":thread["id"]});
    db.execute_batch("UPDATE teacher_assignments SET doc=json_set(doc,'$.status','ended');
        INSERT INTO teacher_assignments(doc) SELECT json_set(doc,'$.id','replacement','$.status','active') FROM teacher_assignments WHERE id='home-a';").unwrap();
    let mut detail = teacher("POST", "queries/get-conversation", query.clone()).unwrap();
    detail.principal.assurance = Assurance::Verified;
    assert!(matches!(
        dispatch_request(&db, detail),
        Err(Error::Forbidden)
    ));
    let detail = family_read(&db, "queries/get-conversation", query.clone(), "y1").unwrap();
    assert_eq!(detail["conversation"]["allowedActions"]["reply"], false);
    db.execute_batch("DELETE FROM guardian_links WHERE student='s1';")
        .unwrap();
    assert!(matches!(start_trip(&db), Err(Error::Forbidden)));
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

#[edaya_foundation::scenario]
fn school_availability_is_shared_within_a_request_and_refreshed_on_the_next() -> Result<()> {
    use edaya_school::{
        domain::{access::authorization::Actor, communications::conversation::RecipientsQuery},
        services::communications::conversation::Conversations,
    };
    let mut db = school();
    enroll(&mut db);
    let now = "2026-09-01T08:30:00Z".parse().unwrap();
    let guardian = profile(Kind::Guardian, "guardian-id", "owner")?;
    let principal = Principal {
        subject: guardian.subject_id.clone(),
        assurance: Assurance::Verified,
        teacher_scope: None,
    };
    let school = guardian.school_id.clone();
    let repo = Store::open(FixtureSql(&db), &school)?;
    let actor = Actor::select(&principal, &school, guardian, None, now)?;
    let open = || Conversations::open(&repo, &actor, now);
    let recipients = || RecipientsQuery { student_id: None };
    let current = open()?;
    assert!(current.recipients(recipients())?.school_available);
    db.execute_batch("UPDATE staff_members SET doc=json_set(doc,'$.isActive',json('false'))")
        .unwrap();
    assert!(current.recipients(recipients())?.school_available);
    assert!(!open()?.recipients(recipients())?.school_available);
    let start =
        json!({"requestId":"office","destination":"school","body":"When?","subject":"Trip"});
    assert!(matches!(
        edaya_foundation::atomic(&db, |tx| family_read(
            tx,
            "commands/start-conversation",
            start,
            "y1"
        )),
        Err(Error::Conflict("SCHOOL_MESSAGES_UNAVAILABLE", _))
    ));
    Ok(())
}

#[edaya_foundation::scenario]
fn guardian_pages_and_notifications_resist_replays_and_older_read_positions() -> Result<()> {
    use edaya_school::ports::notifications::Deliveries;
    let mut db = school();
    enroll(&mut db);
    let start = |subject: &str, stamp: &str| {
        edaya_foundation::atomic(&db, |tx| {
            family_read_at(
                tx,
                "commands/start-conversation",
                json!({
                    "destination":"teacher","teacherId":"teacher-id","studentId":"s1",
                    "requestId":subject,"subject":subject,"body":"When?"
                }),
                "y1",
                stamp.parse().unwrap(),
            )
        })
    };
    let first = start("Trip", "2026-09-01T08:28:00Z")?;
    let second = start("Exam", "2026-09-01T08:29:00Z")?;
    let id = first["id"].as_str().unwrap();
    let page = |offset| {
        family_read(
            &db,
            "queries/list-conversations",
            json!({"limit":1,"offset":offset}),
            "y1",
        )
    };
    assert_eq!(page(0)?["items"][0]["id"], second["id"]);

    let reply = || {
        dispatch_request(
            &db,
            teacher(
                "POST",
                "commands/reply-conversation",
                json!({
                    "conversationId":id,"expectedVersion":1,"requestId":"answer","body":"Nine"
                }),
            )?,
        )
    };
    let accepted = reply()?;
    assert_eq!(reply()?, accepted);
    for (offset, thread) in [(0, &first), (1, &second)] {
        let result = page(offset)?;
        assert_eq!(result["total"], 2);
        assert_eq!(result["unreadCount"], 1);
        assert_eq!(result["items"].as_array().unwrap().len(), 1);
        assert_eq!(result["items"][0]["id"], thread["id"]);
        assert_eq!(result["items"][0]["unread"], offset == 0);
    }
    let history = |before: Option<u32>| {
        family_read(
            &db,
            "queries/get-conversation",
            json!({
                "conversationId":id,"limit":1,"beforeSequence":before
            }),
            "y1",
        )
    };
    for (before, sequence, more) in [(None, 2, true), (Some(2), 1, false)] {
        let result = history(before)?;
        assert_eq!(result["messages"].as_array().unwrap().len(), 1);
        assert_eq!(result["messages"][0]["sequence"], sequence);
        assert_eq!(result["hasMore"], more);
    }
    let mark = |through| {
        edaya_foundation::atomic(&db, |tx| {
            family_read(
                tx,
                "commands/mark-conversation-read",
                json!({"conversationId":id,"throughSequence":through}),
                "y1",
            )
        })
    };
    assert!(matches!(
        mark(3),
        Err(Error::Conflict("CONVERSATION_READ_INVALID", _))
    ));
    for (through, expected) in [(1, 1), (2, 0), (1, 0), (2, 0)] {
        mark(through)?;
        let unread = page(0)?["unreadCount"].as_u64().unwrap();
        assert_eq!(unread, expected);
        edaya_foundation::observe(json!({"through":through,"unread":unread}));
    }
    assert_eq!(history(None)?["conversation"]["unread"], false);
    let school = SchoolId::new("eden")?;
    let notices: Vec<_> = Store::open(FixtureSql(&db), &school)?
        .messages(&school, None)?
        .into_iter()
        .map(|m| m.summary)
        .filter(|s| s.event_key.as_deref() == Some("conversation.message"))
        .map(|s| (s.source_key.unwrap(), s.recipient_id.unwrap()))
        .collect();
    let teacher = ActorId::new("teacher-id")?;
    let other = second["id"].as_str().unwrap();
    assert_eq!(
        notices,
        [
            (format!("conversation.message:{id}:1"), teacher.clone()),
            (format!("conversation.message:{other}:1"), teacher),
            (
                format!("conversation.message:{id}:2"),
                ActorId::new("guardian-id")?
            )
        ]
    );
    Ok(())
}
