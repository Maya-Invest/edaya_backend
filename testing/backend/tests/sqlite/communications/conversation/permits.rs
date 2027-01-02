use super::*;
use edaya_http::AuthorizedThread;
use edaya_sqlite::partition::{Key, Lease, Partition, Ticket, thread_receipt};

fn read(id: &str) -> Result<SchoolRequest> {
    teacher(
        "POST",
        "queries/get-conversation",
        json!({"conversationId":id}),
    )
}

fn reply(id: &str, request: &str, version: u32) -> Result<SchoolRequest> {
    teacher(
        "POST",
        "commands/reply-conversation",
        json!({
            "conversationId":id,"expectedVersion":version,"requestId":request,"body":"At nine"
        }),
    )
}

#[edaya_foundation::scenario]
fn thread_permits_bind_the_original_assignment_but_allow_concurrent_activity() -> Result<()> {
    let mut db = school();
    enroll(&mut db);
    let opened = start_trip(&db)?;
    let id = opened["id"].as_str().unwrap();
    let key = Key::Conversation("eden".into(), id.into());
    db.execute_batch(key.owner().schema()).unwrap();
    let inbox = Store::open(FixtureSql(&db), &SchoolId::new("eden")?)?;
    let issue = |request: SchoolRequest| {
        AuthorizedThread::prepare(&inbox, request, id, "2026-09-01T08:31:00Z".parse().unwrap())
    };
    let resume = |action: AuthorizedThread| {
        edaya_foundation::atomic(&db, |tx| {
            action.execute(&Store::for_thread(FixtureSql(tx), &key)?)
        })
    };
    let detail = issue(read(id)?)?;
    let stale = issue(reply(id, "other", 1)?)?;
    let answer = || resume(issue(reply(id, "answer", 1)?)?);
    let accepted = answer()?;
    assert_eq!(accepted["version"], 2);
    assert_eq!(answer()?, accepted);
    assert!(matches!(
        resume(stale),
        Err(Error::Conflict("CONVERSATION_CHANGED", _))
    ));
    let after = resume(detail)?;
    assert_eq!(after["messages"].as_array().unwrap().len(), 2);
    assert_eq!(after["messages"][1]["body"], "At nine");

    for change in [
        "UPDATE conversations SET doc=json_set(doc,'$.guardianId','another-family')",
        "UPDATE conversations SET doc=json_set(doc,'$.assignmentIds',json_array('replacement'))",
    ] {
        let detail = issue(read(id)?)?;
        let pending = issue(reply(id, "after-change", 2)?)?;
        db.execute_batch(change).unwrap();
        assert!(matches!(resume(detail), Err(Error::Forbidden)));
        assert!(matches!(resume(pending), Err(Error::Forbidden)));
        db.execute("UPDATE conversations SET doc=?", [accepted.to_string()])
            .unwrap();
    }
    Ok(())
}

#[edaya_foundation::scenario]
fn assignment_revocation_drains_permits_and_blocks_both_read_and_reply() -> Result<()> {
    let mut db = school();
    enroll(&mut db);
    let opened = start_trip(&db)?;
    let id = opened["id"].as_str().unwrap();
    let target = Key::Conversation("eden".into(), id.into());
    let owner = Key::SchoolNotifications("eden".into());
    db.execute_batch(owner.owner().schema()).unwrap();
    let now: Instant = "2026-09-01T08:31:00Z".parse().unwrap();
    let at = now.timestamp_millis();
    let (policy, school) = edaya_foundation::atomic(&db, |tx| {
        let sql = FixtureSql(tx);
        let inbox = Partition::open(&sql, &owner)?;
        let install = |source, scope: &str| -> Result<Ticket> {
            let ticket = Ticket {
                source,
                target: owner.clone(),
                scope: scope.into(),
                token: 1,
                until: at + 300_000,
            };
            assert!(inbox.install(
                &Lease {
                    ticket: ticket.clone(),
                    payload: json!(true)
                },
                at
            )?);
            Ok(ticket)
        };
        Ok((
            install(Key::Platform, "policy")?,
            install(Key::School("eden".into()), "school")?,
        ))
    })?;
    let issue = |req: SchoolRequest, time: Instant| {
        edaya_foundation::atomic(&db, |tx| {
            let sql = FixtureSql(tx);
            let inbox = Partition::open(&sql, &owner)?;
            let ticket = inbox.begin_thread(
                &target,
                &thread_receipt(&req)?,
                &policy,
                &school,
                time.timestamp_millis(),
            )?;
            let store = Store::open(&sql, &req.school)?;
            let action = AuthorizedThread::prepare(&store, req, id, time)?;
            Ok((ticket, action))
        })
    };
    let (reader, read_action) = issue(read(id)?, now)?;
    let (writer, reply_action) = issue(reply(id, "send", 1)?, now)?;

    // Invalidation closes admission before revocation can commit. Both abandoned
    // approvals must expire before the assignment is safe to change.
    edaya_foundation::atomic(&db, |tx| {
        let sql = FixtureSql(tx);
        let inbox = Partition::open(&sql, &owner)?;
        inbox.invalidate(&school)?;
        let watermark = inbox.subscription_watermark()?;
        assert_eq!(reader.until, writer.until);
        assert!(inbox.threads_pending(watermark, reader.until - 1)?);
        assert!(!inbox.threads_pending(watermark, reader.until)?);
        Ok(())
    })?;
    let later = Instant::from_timestamp_millis(reader.until).unwrap();
    assert!(matches!(issue(read(id)?, later), Err(Error::Forbidden)));
    assert!(matches!(
        issue(reply(id, "send", 1)?, later),
        Err(Error::Forbidden)
    ));

    db.execute_batch("UPDATE teacher_assignments SET doc=json_set(doc,'$.status','ended')")
        .unwrap();
    let store = Store::open(FixtureSql(&db), &SchoolId::new("eden")?)?;
    for request in [read(id)?, reply(id, "send", 1)?] {
        assert!(matches!(
            AuthorizedThread::prepare(&store, request, id, later),
            Err(Error::Forbidden)
        ));
    }
    // A raw approval must never resume on the inbox itself.
    for action in [read_action, reply_action] {
        assert!(matches!(
            edaya_foundation::atomic(&db, |tx| {
                action.execute(&Store::open(FixtureSql(tx), &SchoolId::new("eden")?)?)
            }),
            Err(Error::Forbidden)
        ));
    }
    Ok(())
}
