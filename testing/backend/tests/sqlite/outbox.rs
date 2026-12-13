use super::*;
use edaya_platform::domain as platform;
use edaya_school::domain::notifications::{delivery, messaging};

use edaya_school::domain::notifications::dispatch::{Acknowledgment, Contacts};
use edaya_school::{
    ports::notifications::{Deliveries, InspectionStore, Queue},
    services::notifications::dispatch::{finish, reserve},
};
fn contacts() -> Contacts {
    let fixture: Value =
        serde_json::from_str(include_str!("../../fixtures/platform.json")).unwrap();
    let settings: platform::SystemSettings =
        serde_json::from_value(fixture["settings"].clone()).unwrap();
    let mut school: platform::Tenant =
        serde_json::from_value(fixture["schools"][0].clone()).unwrap();
    school.policy.notifications = None;
    Contacts {
        policy: school.effective(&settings),
        preferences: None,
        primary: messaging::Primary {
            email: Some("first@example.test".into()),
            ..Default::default()
        },
    }
}
fn queued() -> Connection {
    let mut db = school();
    enroll(&mut db);
    let mut call = submission();
    call["entries"][0]["status"] = json!("absent");
    post(&mut db, SUBMIT, call).unwrap();
    db
}
fn at() -> Instant {
    "2026-09-02T20:00:00Z".parse().unwrap()
}
#[test]
fn claimed_once_and_late_result_cannot_overwrite_newer_attempt_or_read_receipt() -> Result<()> {
    let db = queued();
    let repo = Store::open(Native(&db), &SchoolId::new("eden")?)?;
    let next = || repo.next_delivery().unwrap().unwrap();
    let stale = next();
    let first = reserve(&repo, next(), contacts(), at())?.unwrap();
    assert_eq!(first.destination, "first@example.test");
    assert!(reserve(&repo, stale, contacts(), at())?.is_none());
    assert!(finish(&repo, &first, Acknowledgment::Retry, at())?);
    assert!(reserve(&repo, next(), contacts(), at())?.is_none());
    let later = at() + chrono::Duration::seconds(11);
    let mut updated = contacts();
    updated.preferences = Some(messaging::Settings {
        email_source: messaging::Source::Custom,
        custom_email: Some("new@example.test".into()),
        ..Default::default()
    });
    let second = reserve(&repo, next(), updated, later)?.unwrap();
    assert_eq!(second.destination, "new@example.test");
    assert_eq!(second.idempotency_key, first.idempotency_key);
    assert_ne!(second.attempt_id, first.attempt_id);
    assert!(!finish(&repo, &first, Acknowledgment::Rejected, later)?);
    let mut msg = repo.delivery(&first.delivery_id)?.unwrap().message;
    assert!(delivery::mark_read(&mut msg, later));
    repo.update_delivery(&msg)?;
    assert!(finish(
        &repo,
        &second,
        Acknowledgment::Delivered {
            provider_message_id: "record".into()
        },
        later
    )?);
    assert!(!finish(&repo, &second, Acknowledgment::Uncertain, later)?);
    assert!(repo.next_delivery()?.is_none());
    let row = repo.delivery(&second.delivery_id)?.unwrap();
    assert_eq!(row.message.summary.status, delivery::Status::Read);
    assert_eq!(
        row.outcomes()[0].confirmation,
        delivery::Confirmation::ConfirmedDelivered
    );
    assert_eq!(row.trail.unwrap().channels[0].attempts.len(), 2);
    Ok(())
}
#[test]
fn after_interrupted_send_expiry_stops_automatic_resending() -> Result<()> {
    let db = queued();
    let repo = Store::open(Native(&db), &SchoolId::new("eden")?)?;
    let first = reserve(&repo, repo.next_delivery()?.unwrap(), contacts(), at())?.unwrap();
    let later = at() + chrono::Duration::seconds(62);
    assert!(reserve(&repo, repo.next_delivery()?.unwrap(), contacts(), later)?.is_none());
    assert!(repo.next_delivery()?.is_none());
    assert!(!finish(&repo, &first, Acknowledgment::Rejected, later)?);
    let row = repo.delivery(&first.delivery_id)?.unwrap();
    assert_eq!(
        row.message.summary.failure_reason.as_deref(),
        Some("DELIVERY_UNCERTAIN")
    );
    assert_eq!(
        row.outcomes()[0].confirmation,
        delivery::Confirmation::Uncertain
    );
    Ok(())
}
#[test]
fn no_provider_call_after_access_or_preference_change() -> Result<()> {
    for revoke in [
        "UPDATE guardian_links SET doc=json_set(doc,'$.receivesAttendanceAlerts',json('false'))",
        "DELETE FROM guardian_links",
        "UPDATE guardians SET doc=json_set(doc,'$.hasAccess',json('false'))",
        "UPDATE notification_settings SET doc=json_set(doc,'$.attendanceRecorded.enable_email',json('false'))",
    ] {
        let db = queued();
        let repo = Store::open(Native(&db), &SchoolId::new("eden")?)?;
        let item = repo.next_delivery()?.unwrap();
        db.execute_batch(revoke).unwrap();
        assert!(reserve(&repo, item, contacts(), at())?.is_none());
        assert!(repo.next_delivery()?.is_none());
    }
    Ok(())
}

#[test]
fn notice_sources_keep_independent_limits_and_fifo_order() -> Result<()> {
    use edaya_school::ports::notifications::Notifications;
    let db = school();
    db.execute_batch(r#"
        WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<65)
        INSERT INTO command_receipts(scope, digest, result) SELECT 'scope-'||n, 'digest', '{}' FROM seq;
        INSERT INTO command_outbox(scope, event, resource)
            SELECT scope, 'attendance.recorded', 'sheet' FROM command_receipts
            WHERE scope LIKE 'scope-%' ORDER BY rowid;
        INSERT INTO feedback_forms(doc) VALUES ('{"id":"feedback"}');
        INSERT INTO feedback_rounds(doc) VALUES ('{"id":"survey","templateId":"feedback"}');
        INSERT INTO feedback_outbox(campaign, event, recorded) VALUES ('survey','published','2026-09-01');
        INSERT INTO reminder_changes(event, resource) VALUES ('due','z'), ('due','a');
    "#).unwrap();
    let repo = Store::open(Native(&db), &SchoolId::new("eden")?)?;
    let pending = repo.pending_notices()?;
    assert_eq!(pending.len(), 67);
    assert_eq!(pending[0].0, "scope-1");
    assert_eq!(pending[63].0, "scope-64");
    assert_eq!(
        pending[64],
        (
            "feedback".into(),
            "family_feedback.published".into(),
            "survey".into()
        )
    );
    assert_eq!(pending[65].2, "z");
    assert_eq!(pending[66].2, "a");
    for event in &pending {
        repo.consumed(event, at())?;
    }
    assert_eq!(
        repo.pending_notices()?,
        [(
            "scope-65".into(),
            "attendance.recorded".into(),
            "sheet".into()
        )]
    );
    Ok(())
}
