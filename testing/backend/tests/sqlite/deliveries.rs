use super::*;

const AT: &str = "2026-09-01T08:00:00.123Z";

fn message(db: &Database, id: &str, recipient: &str, event: &str, status: &str) {
    let doc = json!({
        "id":id,"schoolId":"eden","subjectId":"owner","title":"Alert","body":"Notice",
        "recipientKind":"guardian","recipientId":recipient,"eventKey":event,
        "status":status,"sentAt":AT,"createdAt":AT,"updatedAt":AT
    });
    db.execute(
        "INSERT INTO message_deliveries(doc) VALUES(?)",
        [doc.to_string()],
    )
    .unwrap();
}

#[edaya_foundation::scenario]
fn cursor_breaks_timestamp_ties_and_unread_count_follows_the_profile() -> Result<()> {
    let db = school();
    message(&db, "d", "other", "incident.recorded", "sent");
    message(&db, "c", "guardian-id", "conversation.message", "sent");
    message(&db, "b", "guardian-id", "incident.recorded", "sent");
    message(&db, "a", "guardian-id", "incident.recorded", "read");
    let list = |query| family_read(&db, "inbox/deliveries", query, "y1");
    let first = list(json!({"limit":"1"}))?;
    assert_eq!(first["items"][0]["id"], "b");
    assert_eq!(first["unreadCount"], 1);
    assert_eq!(
        first["nextCursor"],
        json!(["2026-09-01T08:00:00.123000Z", "b"]).to_string()
    );
    let mark = |id| {
        family_read(
            &db,
            "commands/mark-delivery-read",
            json!({"deliveryId":id}),
            "y1",
        )
    };
    assert!(matches!(mark("d"), Err(Error::Forbidden)));
    let read = mark("b")?;
    assert_eq!(read["status"], "read");
    assert_eq!(mark("b")?, read);
    let last = list(json!({"limit":"1","cursor":first["nextCursor"]}))?;
    assert_eq!(last["items"][0]["id"], "a");
    assert_eq!(last["unreadCount"], 0);
    assert_eq!(last.get("nextCursor"), Some(&Value::Null));
    assert_eq!(list(json!({}))?["items"].as_array().unwrap().len(), 2);
    Ok(())
}

#[edaya_foundation::scenario]
fn inbox_rejects_invalid_limits_cursors_and_staff_sessions() {
    let mut db = school();
    for query in [
        json!({"limit":1}),
        json!({"limit":"0"}),
        json!({"limit":"101"}),
        json!({"cursor":"null"}),
        json!({"cursor":json!([AT,""]).to_string()}),
        json!({"cursor":json!(["2026-09-01T08:00:00+00:00","a"]).to_string()}),
    ] {
        assert!(matches!(
            family_read(&db, "inbox/deliveries", query, "y1"),
            Err(Error::Invalid(_))
        ));
    }
    assert!(matches!(
        request(&mut db, "GET", "inbox/deliveries", json!({})),
        Err(Error::Forbidden)
    ));
}

#[edaya_foundation::scenario]
fn queue_preserves_immediate_work_offsets_and_insertion_order_on_reopen() -> Result<()> {
    use edaya_school::ports::notifications::Queue;
    let db = school();
    for (id, status, deadline) in [
        ("done", "sent", None),
        ("late", "pending", Some("2026-09-01T08:01:00Z")),
        ("retry", "sending", Some("2026-09-01T10:00:00+02:00")),
        ("same", "pending", Some("2026-09-01T08:00:00Z")),
        ("now", "pending", None),
    ] {
        message(&db, id, "guardian-id", "incident.recorded", "sent");
        db.execute(
            "INSERT INTO notification_outbox(delivery,status,next_attempt) VALUES(?,?,?)",
            edaya_foundation::params![id, status, deadline],
        )
        .unwrap();
    }
    db.execute_batch(SCHEMA).unwrap();
    let repo = Store::open(FixtureSql(&db), &SchoolId::new("eden")?)?;
    for id in ["now", "retry", "same", "late"] {
        assert_eq!(repo.next_delivery()?.unwrap().id, id);
        db.execute(
            "UPDATE notification_outbox SET status='sent' WHERE delivery=?",
            [id],
        )
        .unwrap();
    }
    assert!(repo.next_delivery()?.is_none());
    Ok(())
}

#[edaya_foundation::scenario]
fn rescheduling_only_revives_selected_reminders_for_the_same_source() -> Result<()> {
    use edaya_school::ports::notifications::{Notifications, Queue};
    let db = school();
    for (id, key, status) in [
        ("selected", "lesson", "pending"),
        ("unselected", "lesson", "pending"),
        ("sent", "lesson", "sent"),
        ("different", "exam", "cancelled"),
    ] {
        message(&db, id, "guardian-id", "reminder", "pending");
        db.execute(
            "UPDATE message_deliveries SET doc=json_set(doc,'$.sourceKey',?1) WHERE id=?2",
            [key, id],
        )
        .unwrap();
        db.execute(
            "INSERT INTO notification_outbox(delivery,status) VALUES(?,?)",
            [id, status],
        )
        .unwrap();
    }
    let repo = Store::open(FixtureSql(&db), &SchoolId::new("eden")?)?;
    repo.cancel_scheduled("lesson")?;
    assert!(repo.next_delivery()?.is_none());
    let at = AT.parse().unwrap();
    repo.reschedule(
        "lesson",
        &["selected".into(), "sent".into(), "different".into()],
        at,
    )?;
    let next = repo.next_delivery()?.unwrap();
    assert_eq!(next.id, "selected");
    assert_eq!(next.at, Some(at));
    assert_eq!(
        count_rows(&db, "notification_outbox WHERE status='pending'"),
        1
    );
    assert_eq!(
        count_rows(&db, "notification_outbox WHERE status='sent'"),
        1
    );
    Ok(())
}
