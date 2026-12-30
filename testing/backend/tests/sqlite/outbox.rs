use super::*;
mod authorization;
mod completion;
use edaya_platform::domain as platform;
use edaya_school::domain::notifications::{delivery, messaging};

use edaya_school::domain::notifications::dispatch::{Acknowledgment, Contacts};
use edaya_school::{
    ports::notifications::{Deliveries, DeliveryLookup, Queue},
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
fn queued() -> Database {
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
#[edaya_foundation::scenario]
fn claimed_once_and_late_result_cannot_overwrite_newer_attempt_or_read_receipt() -> Result<()> {
    let db = queued();
    let repo = Store::open(FixtureSql(&db), &SchoolId::new("eden")?)?;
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
#[edaya_foundation::scenario]
fn after_interrupted_send_expiry_stops_automatic_resending() -> Result<()> {
    let db = queued();
    let repo = Store::open(FixtureSql(&db), &SchoolId::new("eden")?)?;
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
#[edaya_foundation::scenario]
fn no_provider_call_after_access_or_preference_change() -> Result<()> {
    for revoke in [
        "UPDATE guardian_links SET doc=json_set(doc,'$.receivesAttendanceAlerts',json('false'))",
        "DELETE FROM guardian_links",
        "UPDATE guardians SET doc=json_set(doc,'$.hasAccess',json('false'))",
        "UPDATE notification_settings SET doc=json_set(doc,'$.attendanceRecorded.enable_email',json('false'))",
    ] {
        let db = queued();
        let repo = Store::open(FixtureSql(&db), &SchoolId::new("eden")?)?;
        let item = repo.next_delivery()?.unwrap();
        db.execute_batch(revoke).unwrap();
        assert!(reserve(&repo, item, contacts(), at())?.is_none());
        assert!(repo.next_delivery()?.is_none());
    }
    Ok(())
}

#[edaya_foundation::scenario]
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
    let repo = Store::open(FixtureSql(&db), &SchoolId::new("eden")?)?;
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

#[edaya_foundation::scenario]
fn publications_recover_lost_messages_and_ignore_old_attempts() -> Result<()> {
    let db = queued();
    let school = SchoolId::new("eden")?;
    let repo = Store::open(FixtureSql(&db), &school)?;
    let start = at();
    let batch = repo.publish_deliveries(start)?;
    assert_eq!(batch.tickets.len(), 1);
    let first = &batch.tickets[0];
    assert_eq!(first.len(), 32);
    assert!(repo.publish_deliveries(start)?.tickets.is_empty());
    // A failed producer releases its own ticket. Late failures must leave newer work intact.
    edaya_sqlite::dispatch::release(&FixtureSql(&db), &batch.tickets)?;
    let second = repo.publish_deliveries(start)?;
    assert_ne!(second.tickets, batch.tickets);
    edaya_sqlite::dispatch::release(&FixtureSql(&db), &batch.tickets)?;
    assert!(repo.delivery_candidate(first, start)?.is_none());
    assert!(
        repo.delivery_candidate(&second.tickets[0], start)?
            .is_some()
    );
    let recovered_at = Instant::from_timestamp_millis(second.wake_ms.unwrap()).unwrap();
    let recovered = repo.publish_deliveries(recovered_at)?;
    assert!(
        repo.delivery_candidate(&second.tickets[0], recovered_at)?
            .is_none()
    );
    let ticket = &recovered.tickets[0];
    let job = repo.delivery_candidate(ticket, recovered_at)?.unwrap();
    let send = reserve(&repo, job, contacts(), recovered_at)?.unwrap();
    assert!(repo.delivery_candidate(ticket, recovered_at)?.is_none());
    assert!(finish(&repo, &send, Acknowledgment::Retry, recovered_at)?);
    let waiting = repo.publish_deliveries(recovered_at)?;
    assert!(waiting.tickets.is_empty());
    let due = recovered_at + chrono::Duration::seconds(10);
    assert_eq!(waiting.wake_ms, Some(due.timestamp_millis()));
    let due_now = repo.publish_deliveries(due)?;
    let again = repo.delivery_candidate(&due_now.tickets[0], due)?.unwrap();
    assert!(repo.delivery_candidate(ticket, due)?.is_none());
    let send = reserve(&repo, again, contacts(), due)?.unwrap();
    assert!(finish(&repo, &send, Acknowledgment::Uncertain, due)?);
    assert!(
        repo.publish_deliveries(due + chrono::Duration::hours(1))?
            .tickets
            .is_empty()
    );
    Ok(())
}

#[edaya_foundation::scenario]
fn dead_letter_waits_for_explicit_replay() -> Result<()> {
    let db = queued();
    let school = SchoolId::new("eden")?;
    let repo = Store::open(FixtureSql(&db), &school)?;
    let batch = repo.publish_deliveries(at())?;
    let ticket = &batch.tickets[0];
    edaya_sqlite::dispatch::quarantine(&FixtureSql(&db), ticket)?;
    let now = at() + chrono::Duration::hours(1);
    let held = repo.publish_deliveries(now)?;
    assert!(held.tickets.is_empty() && held.wake_ms.is_none());
    let job = repo.delivery_candidate(ticket, now)?.unwrap();
    assert!(reserve(&repo, job, contacts(), now)?.is_some());
    assert!(repo.delivery_candidate(ticket, now)?.is_none());
    Ok(())
}

#[edaya_foundation::scenario]
fn large_invitation_batches_pause_at_capacity_and_resume_on_claim() -> Result<()> {
    let db = platform_db();
    let repo = edaya_sqlite::platform::PlatformStore::new(FixtureSql(&db));
    db.execute_batch(
        "WITH RECURSIVE ids(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM ids WHERE n<500)
         INSERT INTO profile_routes SELECT n,'eden',n,'contact',1,'guardian',1,1,'2030' FROM ids;
         INSERT INTO profile_routes VALUES('expired','eden','old','contact',1,'guardian',1,1,'2020');",
    ).unwrap();
    let mut tickets = Vec::new();
    for _ in 0..4 {
        tickets.extend(repo.publish_invitations(at())?.tickets);
    }
    assert_eq!(tickets.len(), 128);
    let busy = repo.publish_invitations(at())?;
    assert!(busy.tickets.is_empty() && busy.wake_ms.is_some());
    db.execute(
        "UPDATE profile_routes SET queued=0 WHERE id IN
        (SELECT id FROM dispatch_leases WHERE ticket=?)",
        [&tickets[0]],
    )
    .unwrap();
    edaya_sqlite::dispatch::release(&FixtureSql(&db), &tickets[..1])?;
    assert_eq!(repo.publish_invitations(at())?.tickets.len(), 1);
    assert!(repo.publish_invitations(at())?.tickets.is_empty());
    Ok(())
}

#[edaya_foundation::scenario]
fn platform_paces_providers_independently_and_rechecks_invitation_policy() -> Result<()> {
    use edaya_sqlite::{dispatch::Invitation, platform::PlatformStore};
    let db = platform_db();
    let repo = PlatformStore::new(FixtureSql(&db));
    assert_eq!(repo.provider_slot("email", at(), 10)?, 0);
    assert_eq!(repo.provider_slot("email", at(), 10)?, 100);
    assert_eq!(repo.provider_slot("push", at(), 50)?, 0);
    assert_eq!(
        repo.provider_slot("email", at() + chrono::Duration::seconds(1), 10)?,
        0
    );
    assert!(repo.provider_slot("email", at(), 0).is_err());
    for i in 0..70 {
        db.execute(
            "INSERT INTO profile_routes VALUES(?1,'eden',?1,'contact',1,'guardian',1,1,'2030')",
            [i.to_string()],
        )
        .unwrap();
    }
    let batch = repo.publish_invitations(at())?;
    assert_eq!(batch.tickets.len(), 32);
    assert_eq!(batch.wake_ms, Some(at().timestamp_millis() + 100));
    assert_eq!(repo.publish_invitations(at())?.tickets.len(), 32);
    assert_eq!(repo.publish_invitations(at())?.tickets.len(), 6);
    assert!(repo.publish_invitations(at())?.tickets.is_empty());
    let ticket = &batch.tickets[0];
    let Some(Invitation::Profile(school, id)) = repo.invitation_ticket(ticket)? else {
        panic!("expected profile ticket")
    };
    assert_eq!(school.as_str(), "eden");
    db.execute(
        "UPDATE tenants SET doc=json_set(doc,'$.policy.active',json('false')) WHERE id='eden'",
        [],
    )
    .unwrap();
    assert!(repo.invitation_ticket(ticket)?.is_none());
    db.execute(
        "UPDATE tenants SET doc=json_set(doc,'$.policy.active',json('true')) WHERE id='eden'",
        [],
    )
    .unwrap();
    db.execute(
        "UPDATE profile_routes SET revision=revision+1 WHERE id=?",
        [id],
    )
    .unwrap();
    assert!(repo.invitation_ticket(ticket)?.is_none());
    assert_eq!(repo.publish_invitations(at())?.tickets.len(), 1);
    Ok(())
}

use edaya_application::delivery as flow;
use edaya_school::domain::notifications::dispatch::Send;
use futures_executor::block_on;
use std::cell::Cell;

struct Provider<'a> {
    db: &'a Database,
    permitted: bool,
    calls: Cell<u32>,
    outcome: Cell<Option<Acknowledgment>>,
}
impl flow::DeliveryQuota for Provider<'_> {
    async fn reserve(&self, method: &str, attempt: Option<&str>) -> bool {
        assert_eq!(method, "email");
        assert!(attempt.is_some());
        self.permitted
    }
}
impl flow::DeliveryProvider for Provider<'_> {
    type Error = Error;
    async fn send(&self, send: &Send) -> Acknowledgment {
        assert!(self.db.is_autocommit());
        assert_eq!(send.destination, "first@example.test");
        self.calls.set(self.calls.get() + 1);
        self.outcome.take().expect("duplicate send")
    }
    async fn finish(&self, id: String, attempt: String, result: Acknowledgment) -> Result<()> {
        let school = SchoolId::new("eden")?;
        let repo = Store::open(FixtureSql(self.db), &school)?;
        assert!(
            edaya_school::services::notifications::dispatch::finish_attempt(
                &repo,
                &school,
                &id,
                &attempt,
                result,
                at()
            )?
        );
        Ok(())
    }
}
#[edaya_foundation::scenario]
fn delivery_receipts_are_terminal_except_for_confirmed_throttling() -> Result<()> {
    use delivery::Confirmation::*;
    for (permitted, outcome, status, expected) in [
        (false, None, "retry_scheduled", Pending),
        (
            true,
            Some(Acknowledgment::Retry),
            "retry_scheduled",
            Pending,
        ),
        (true, Some(Acknowledgment::Rejected), "rejected", Failed),
        (
            true,
            Some(Acknowledgment::Uncertain),
            "uncertain",
            Uncertain,
        ),
        (
            true,
            Some(Acknowledgment::Accepted {
                provider_message_id: "receipt".into(),
            }),
            "sent",
            AcceptedOnly,
        ),
        (
            true,
            Some(Acknowledgment::Delivered {
                provider_message_id: "receipt".into(),
            }),
            "sent",
            ConfirmedDelivered,
        ),
    ] {
        let db = queued();
        let repo = Store::open(FixtureSql(&db), &SchoolId::new("eden")?)?;
        let candidate = repo.next_delivery()?.unwrap();
        let id = candidate.id.clone();
        let send = reserve(&repo, candidate, contacts(), at())?;
        let provider = Provider {
            db: &db,
            permitted,
            calls: Cell::new(0),
            outcome: Cell::new(outcome),
        };
        assert_eq!(block_on(flow::deliver(&provider, send))?, status);
        assert_eq!(block_on(flow::deliver(&provider, None))?, "stale");
        assert_eq!(provider.calls.get(), u32::from(permitted));
        assert_eq!(repo.next_delivery()?.is_some(), status == "retry_scheduled");
        assert_eq!(
            repo.delivery(&id)?.unwrap().outcomes()[0].confirmation,
            expected
        );
    }
    Ok(())
}
#[edaya_foundation::scenario]
fn suspended_or_revoked_recipient_suppresses_work_before_delivery_and_publishes_the_decision()
-> Result<()> {
    for suspended in [true, false] {
        let db = queued();
        let repo = Store::open(FixtureSql(&db), &SchoolId::new("eden")?)?;
        let job = repo.next_delivery()?;
        let mut wakes = vec![];
        let published = Cell::new(false);
        let release = block_on(flow::claim(
            job,
            async |_| {
                let mut c = contacts();
                c.policy.active = !suspended;
                let resolved = flow::contacts(
                    c.policy,
                    async || Ok::<_, Error>(None),
                    async || {
                        assert!(!suspended);
                        Ok(c.primary)
                    },
                )
                .await?;
                if !suspended {
                    db.execute_batch("DELETE FROM guardian_links").unwrap();
                }
                Ok((resolved, 7))
            },
            async |delay| {
                wakes.push(delay);
                Ok(())
            },
            async |candidate, c, v| {
                assert_eq!(v, 7);
                reserve(&repo, candidate, c, at())
            },
            async || {
                published.set(true);
                Ok(())
            },
        ))?;
        assert!(release.is_none() && published.get());
        assert_eq!(wakes, [61000, 1000]);
        assert!(repo.next_delivery()?.is_none());
    }
    Ok(())
}
#[edaya_foundation::scenario]
fn delivery_preview_requires_authorization_and_keeps_provider_diagnostics_private() -> Result<()> {
    use flow::Inspection::*;
    let denied = block_on(flow::inspect(
        Preview,
        async || Err(Error::Forbidden),
        |_| panic!("preview after denial"),
    ));
    assert_eq!(denied, Err(Error::Forbidden));
    let authorize =
        async || Ok::<_, Error>(json!({"input":{"event":"absence"},"internal":"fixture"}));
    let configuration = block_on(flow::inspect(Configuration, authorize, |ctx| {
        assert!(ctx.is_none());
        Ok(json!({"adapters":[],"whatsappVariants":[]}))
    }))?;
    assert_eq!(configuration["availability"]["adapters"], json!([]));
    for result in [
        json!({"available":true,"content":{"text":"absent"}}),
        json!({"available":false,"reason":"offline"}),
    ] {
        let visible = block_on(flow::inspect(Preview, authorize, |ctx| {
            assert_eq!(ctx.unwrap()["input"]["event"], "absence");
            Ok(result.clone())
        }))?;
        assert!(visible.get("internal").is_none());
        assert_eq!(visible["available"], result["available"]);
        assert_eq!(visible["content"], result["content"]);
        assert_eq!(visible["reason"], result["reason"]);
    }
    assert_eq!(
        block_on(flow::inspect(Preview, authorize, |_| Ok(
            json!({"available":true})
        ))),
        Err(Error::Storage)
    );
    Ok(())
}

fn write<T>(db: &Database, run: impl FnOnce(&Store<FixtureSql<'_>>) -> Result<T>) -> Result<T> {
    edaya_foundation::atomic(db, |tx| {
        run(&Store::open(FixtureSql(tx), &SchoolId::new("eden")?)?)
    })
}

fn reserve_whatsapp(db: &Database) -> Result<Send> {
    db.execute_batch("UPDATE notification_settings SET doc=json_set(doc,'$.attendanceRecorded.enable_sms',json('true'))").unwrap();

    let mut contact = contacts();
    contact.primary.phone = Some("+15555550123".into());
    contact.preferences = Some(messaging::Settings {
        email_enabled: false,
        phone_enabled: true,
        phone_method: messaging::Method::Whatsapp,
        ..Default::default()
    });
    contact
        .policy
        .allowed_channels
        .push(platform::Channel::Whatsapp);
    let sent = write(db, |repo| {
        reserve(repo, repo.next_delivery()?.unwrap(), contact, at())
    })?
    .unwrap();
    assert_eq!(sent.method, "whatsapp");
    Ok(sent)
}

#[edaya_foundation::scenario]
fn whatsapp_receipts_update_only_the_matching_transport_attempt() -> Result<()> {
    use edaya_school::services::notifications::dispatch::whatsapp_receipt;
    for interrupted in [true, false] {
        let db = queued();
        let sent = reserve_whatsapp(&db)?;
        let school = SchoolId::new("eden")?;
        let repo = Store::open(FixtureSql(&db), &school)?;
        let attempt = &sent.attempt_id;
        let apply = |attempt, provider: &str, status: &str, offset| {
            write(&db, |repo| {
                whatsapp_receipt(
                    repo,
                    &school,
                    &sent.delivery_id,
                    attempt,
                    delivery::Receipt {
                        status: status.into(),
                        provider_message_id: provider.into(),
                        destination: None,
                        occurred_at: at() + chrono::Duration::seconds(offset),
                    },
                )
            })
        };
        assert!(apply(attempt, "wamid.1", "sent", 1).is_err());
        if interrupted {
            // The Graph response committed in the provider index but FINISH
            // never reached the delivery owner before the lease expired.
            let later = at() + chrono::Duration::seconds(62);
            assert!(
                write(&db, |repo| reserve(
                    repo,
                    repo.next_delivery()?.unwrap(),
                    contacts(),
                    later
                ))?
                .is_none()
            );
            assert_eq!(
                repo.delivery(&sent.delivery_id)?.unwrap().outcomes()[0].confirmation,
                delivery::Confirmation::Uncertain
            );
        } else {
            assert!(write(&db, |repo| finish(
                repo,
                &sent,
                Acknowledgment::Accepted {
                    provider_message_id: "wamid.1".into()
                },
                at()
            ))?);
        }
        assert!(!apply("foreign", "wamid.1", "read", 1)?);
        if !interrupted {
            assert!(!apply(attempt, "foreign", "read", 1)?);
        }
        assert!(apply(attempt, "wamid.1", "failed", 2)?);
        let load = || repo.delivery(&sent.delivery_id).unwrap().unwrap();
        assert_eq!(
            load().outcomes()[0].confirmation,
            delivery::Confirmation::Failed
        );
        assert!(apply(attempt, "wamid.1", "delivered", 3)?);
        assert!(!apply(attempt, "wamid.1", "delivered", 3)?);
        assert!(!apply(attempt, "wamid.1", "read", 1)?);
        assert!(!apply(attempt, "wamid.1", "failed", 4)?);
        assert!(apply(attempt, "wamid.1", "read", 4)?);
        let record = load();
        assert_eq!(
            record.outcomes()[0].confirmation,
            delivery::Confirmation::Read
        );
        assert_eq!(record.message.summary.status, delivery::Status::Sent);
        assert_eq!(
            record.trail.unwrap().channels[0].attempts[0].receipts.len(),
            3
        );
        assert!(repo.next_delivery()?.is_none());
    }
    Ok(())
}
