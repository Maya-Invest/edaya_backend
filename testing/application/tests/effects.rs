//! Exercise ambiguous external results independently of the Worker runtime.
use edaya_application::{
    access,
    delivery::{self, DeliveryQuota, InvitationProvider, MailOutcome},
    files::{self, BlobStorage, Disposal},
    identity::{self, AccountAccess},
    imports::{self, ImportProcessing, SaveFailure, TabularCodec},
    jobs::{self, BillingWake, JobOutcome},
    projections,
};
use edaya_foundation::Database;
use edaya_identity::{
    domain::{Result as Answer, STORAGE},
    services::{Call, Output},
};
use edaya_school::domain::{
    Error, Instant, Result, SchoolId,
    documents::files::Attachment,
    imports::{FileRevision, ImportKind, Parsed, Upload},
    notifications::dispatch::Acknowledgment,
};
use futures_executor::block_on;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};

#[edaya_foundation::scenario]
fn projection_publication_and_acknowledgement_can_each_be_replayed() {
    let db = Database::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE pending(id INTEGER PRIMARY KEY);
        INSERT INTO pending VALUES(1);
        CREATE TABLE received(id INTEGER PRIMARY KEY);",
    )
    .unwrap();
    let drain = |failure| {
        block_on(projections::drain(
            2,
            || {
                Ok(db
                    .query_row("SELECT max(id) FROM pending", [], |row| {
                        row.get::<_, Option<i64>>(0)
                    })
                    .unwrap())
            },
            async |id| {
                db.execute("INSERT OR IGNORE INTO received VALUES(?)", [id])
                    .unwrap();
                if failure == 1 {
                    Err(Error::Storage)
                } else {
                    Ok(())
                }
            },
            async |id, ()| {
                if failure == 2 {
                    return Err(Error::Storage);
                }
                db.execute("DELETE FROM pending WHERE id=?", [id]).unwrap();
                Ok(())
            },
        ))
    };
    for failure in [1, 2] {
        assert_eq!(drain(failure), Err(Error::Storage));
        assert_eq!(
            db.query_row("SELECT count(*) FROM pending", [], |row| row
                .get::<_, i64>(0))
                .unwrap(),
            1
        );
    }
    assert_eq!(drain(0), Ok(JobOutcome::Complete));
    assert_eq!(
        db.query_row("SELECT count(*) FROM received", [], |row| row
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM pending", [], |row| row
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
}
struct Billing(Cell<u32>);
impl BillingWake for Billing {
    type Error = Error;
    fn pending(&self) -> Result<Option<String>> {
        Ok(Some(self.0.get().to_string()))
    }
    async fn notify(&self) -> Result<bool> {
        let version = self.0.get();
        self.0.set(version + 1);
        Ok(version > 0)
    }
    fn acknowledge(&self, token: &str) -> Result<()> {
        assert_eq!(token, "1");
        assert_eq!(self.0.get(), 2);
        Ok(())
    }
}
#[edaya_foundation::scenario]
fn billing_acknowledges_only_the_wake_that_was_delivered() {
    let host = Billing(Cell::new(0));
    assert_eq!(
        block_on(jobs::wake_billing(&host)),
        Ok(JobOutcome::Continue)
    );
    assert_eq!(
        block_on(jobs::wake_billing(&host)),
        Ok(JobOutcome::Complete)
    );
}
#[derive(Default)]
struct Provider {
    attempts: Cell<u32>,
    delayed: Cell<u32>,
    retryable: bool,
    events: RefCell<Vec<String>>,
}
impl DeliveryQuota for Provider {
    async fn reserve(&self, method: &str, attempt: Option<&str>) -> bool {
        assert_eq!(method, "whatsapp");
        assert_eq!(attempt, None);
        true
    }
}
impl InvitationProvider for Provider {
    async fn delay(&self, seconds: u64) {
        assert_eq!(seconds, 5);
        self.delayed.set(self.delayed.get() + 1);
    }
    async fn send(&self, _: &Value) -> std::result::Result<(), Acknowledgment> {
        self.attempts.set(self.attempts.get() + 1);
        if self.retryable {
            Err(Acknowledgment::Retry)
        } else {
            Err(Acknowledgment::Uncertain)
        }
    }
}
#[edaya_foundation::scenario]
fn only_a_confirmed_throttle_is_retried() {
    for retryable in [true, false] {
        let host = Provider {
            retryable,
            ..Default::default()
        };
        let status = block_on(delivery::invite(&host, &json!({"contactChannel":"phone"})));
        if retryable {
            assert_eq!(status, MailOutcome::Failed);
            assert_eq!((host.attempts.get(), host.delayed.get()), (2, 1));
        } else {
            assert_eq!(status, MailOutcome::Uncertain);
            assert_eq!((host.attempts.get(), host.delayed.get()), (1, 0));
        }
    }
}
impl AccountAccess for Provider {
    async fn call(&self, c: &Call) -> Answer<Output> {
        self.events.borrow_mut().push(c.action.clone());
        match &*c.action {
            "otp/start" => Ok(Output {
                delivery: Some(json!({"challenge":"proof"})),
                ..Default::default()
            }),
            "delivery" => {
                assert_eq!(c.body, json!({"challenge":"proof","status":"uncertain"}));
                Ok(Output::default())
            }
            "revoke" => Ok(Output {
                body: json!({"auditProjectionPending":true}),
                projection: Some(json!({"id":"event"})),
                ..Default::default()
            }),
            "maintenance" => Ok(Output {
                body: json!([{"projection":1}]),
                ..Default::default()
            }),
            "ack" => Ok(Output::default()),
            _ => panic!("unexpected command"),
        }
    }
    async fn project(&self, _: &Value) -> Answer<()> {
        self.events.borrow_mut().push("project".into());
        if self.retryable { Ok(()) } else { Err(STORAGE) }
    }
    async fn deliver(&self, _: &Value) -> Answer<&'static str> {
        self.events.borrow_mut().push("send".into());
        Err(STORAGE)
    }
}
#[edaya_foundation::scenario]
fn a_lost_identity_delivery_is_recorded_and_only_published_projections_are_acknowledged() {
    let mut host = Provider::default();
    let call = Call {
        action: "otp/start".into(),
        ..Default::default()
    };
    block_on(identity::execute(&host, &call)).unwrap();
    assert_eq!(block_on(identity::maintain(&host)), Err(STORAGE));
    host.retryable = true;
    block_on(identity::maintain(&host)).unwrap();
    assert_eq!(
        *host.events.borrow(),
        [
            "otp/start",
            "send",
            "delivery",
            "maintenance",
            "project",
            "maintenance",
            "project",
            "ack"
        ]
    );
}

struct Storage {
    rejected: bool,
    events: RefCell<Vec<&'static str>>,
}
impl BlobStorage for Storage {
    async fn read(&self, _: &Attachment) -> Result<Vec<u8>> {
        unreachable!()
    }
    async fn write(&self, key: &str, mime: &str, body: Vec<u8>) -> Result<()> {
        assert_eq!(key, "schools/eden/imports/a/rev");
        assert_eq!(mime, "text/csv");
        assert_eq!(body, b"name");
        self.events.borrow_mut().push("write");
        Ok(())
    }
    async fn delete(&self, _: &str) -> Result<()> {
        self.events.borrow_mut().push("delete");
        Ok(())
    }
}
impl TabularCodec for Storage {
    fn parse(&self, workbook: bool, _: &[u8]) -> Result<Parsed> {
        assert!(!workbook);
        self.events.borrow_mut().push("parse");
        Ok(Parsed {
            headers: vec!["name".into()],
            rows: vec![],
            sheet: None,
        })
    }
}
impl ImportProcessing for Storage {
    type Error = Error;
    fn storage(&self) -> &impl BlobStorage {
        self
    }
    async fn authorize(&mut self, _: &Upload) -> Result<String> {
        self.events.borrow_mut().push("authorize");
        Ok("rev".into())
    }
    async fn save(
        &mut self,
        _: Upload,
        _: Parsed,
        digest: String,
        _: &str,
    ) -> std::result::Result<FileRevision, SaveFailure<Error>> {
        assert_eq!(digest, edaya_identity::services::crypto::sha(b"name"));
        self.events.borrow_mut().push("save");
        if self.rejected {
            Err(SaveFailure::Rejected(Error::Forbidden))
        } else {
            Err(SaveFailure::Unknown(Error::Storage))
        }
    }
}
#[edaya_foundation::scenario]
fn ambiguous_import_commit_retains_the_uploaded_bytes() {
    for rejected in [true, false] {
        let mut host = Storage {
            rejected,
            events: Default::default(),
        };
        let upload = Upload {
            batch_id: "a".into(),
            file_id: None,
            kind: ImportKind::Students,
            file_name: "File.CSV".into(),
        };
        let school = SchoolId::new("eden").unwrap();
        let result = block_on(imports::submit(
            &mut host,
            &school,
            upload,
            b"name".to_vec(),
        ));
        let mut events = vec!["authorize", "parse", "write", "save"];
        if rejected {
            events.push("delete");
        }
        assert_eq!(
            result.err(),
            Some(if rejected {
                Error::Forbidden
            } else {
                Error::Storage
            })
        );
        assert_eq!(*host.events.borrow(), events);
    }
}
fn now() -> Instant {
    "2026-10-31T08:30:00.000Z".parse().unwrap()
}
impl Disposal for Storage {
    type Error = Error;
    fn due(&self) -> Result<Option<(String, Instant)>> {
        Ok(Some(("key".into(), now())))
    }
    async fn reserve(&self, _: &str) -> Result<bool> {
        self.events.borrow_mut().push("claim");
        Ok(true)
    }
    async fn delete(&self, key: &str) -> Result<()> {
        BlobStorage::delete(self, key).await
    }
    async fn finish(&self, _: String) -> Result<bool> {
        self.events.borrow_mut().push("ack");
        Ok(false)
    }
}
#[edaya_foundation::scenario]
fn unfinished_disposals_schedule_recovery_after_the_delete() {
    let host = Storage {
        rejected: false,
        events: Default::default(),
    };
    let job = block_on(files::cleanup(&host, now)).unwrap();
    assert_eq!(job.delay_ms(now()), Some(60_000));
    assert_eq!(*host.events.borrow(), ["claim", "delete", "ack"]);
}
#[edaya_foundation::scenario]
fn privilege_resolution_fails_closed_on_an_unavailable_school() {
    let id = SchoolId::new("eden").unwrap();
    let result = block_on(access::privileged(Some(vec![id]), async |_| {
        Err(Error::Storage)
    }));
    assert_eq!(result, Err(Error::Storage));
}

#[edaya_foundation::scenario]
fn import_failure_marker_runs_after_rollback_and_can_resume() {
    let mut db = Database::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE attempts(id INTEGER PRIMARY KEY, state TEXT);
        INSERT INTO attempts VALUES(1,'running');",
    )
    .unwrap();
    let db = RefCell::new(&mut db);
    let calls = Cell::new(0);
    let result = block_on(imports::advance(
        async || {
            calls.set(calls.get() + 1);
            if calls.get() > 1 {
                return Ok(imports::Step::Idle);
            }
            let db = db.borrow();
            let outcome: Result<()> = edaya_foundation::atomic(&db, |tx| {
                tx.execute("UPDATE attempts SET state='done' WHERE id=1", [])
                    .unwrap();
                Err(Error::Storage)
            });
            assert_eq!(outcome, Err(Error::Storage));
            Ok::<_, Error>(imports::Step::RolledBack(Some(1)))
        },
        async |id| {
            let db = db.borrow();
            assert!(db.is_autocommit());
            assert_eq!(
                db.execute(
                    "UPDATE attempts SET state='failed' WHERE id=? AND state='running'",
                    [id]
                )
                .unwrap(),
                1
            );
            Ok(true)
        },
        now,
    ));
    assert_eq!(result, Ok(JobOutcome::Complete));
    assert_eq!(calls.get(), 2);
}

#[edaya_foundation::scenario]
fn billing_continuation_is_scheduled_before_documents_fail() {
    use jobs::SchoolTask::*;
    let wake = Cell::new(None);
    let result = block_on(jobs::school_tick(
        async |task| match task {
            Billing => Ok(true),
            Documents => {
                assert_eq!(wake.get(), Some(1_000));
                Err("documents")
            }
            _ => Ok(false),
        },
        async |ms| {
            wake.set(Some(ms));
            Ok(())
        },
    ));
    assert_eq!(result, Err("documents"));
}

#[edaya_foundation::scenario]
fn a_scheduler_failure_only_interrupts_school_work_that_needs_a_wake() {
    use jobs::SchoolTask::*;
    for (pending, expected) in [(false, Ok(())), (true, Err("scheduler"))] {
        let result = block_on(jobs::school_tick(
            async |task| Ok(pending && task == Billing),
            async |ms| {
                assert_eq!(ms, 1_000);
                Err("scheduler")
            },
        ));
        assert_eq!(result, expected);
    }
}

#[edaya_foundation::scenario]
fn maintenance_arms_recovery_and_keeps_independent_work_running() {
    use jobs::SchoolTask::*;
    let mut calls = vec![];
    let mut wakes = vec![];
    let mut deadline = i64::MAX;
    block_on(jobs::school_tick(
        async |task| {
            calls.push(task);
            match task {
                ReclaimImports | PublishSchool => Err(Error::Storage),
                _ => Ok(matches!(task, Materialize | Billing | Documents)),
            }
        },
        async |ms| {
            wakes.push(ms);
            // The host keeps the earliest alarm. Hold the clock at zero.
            deadline = deadline.min(ms);
            Ok(())
        },
    ))
    .unwrap();
    assert_eq!(
        calls,
        [
            Signal,
            Materialize,
            Imports,
            Billing,
            Documents,
            Signal,
            ReclaimImports,
            DisposeFiles,
            PublishSchool,
            PublishInvites
        ]
    );
    assert_eq!(wakes, [1000, 60000, 30000]);
    assert_eq!(deadline, 1_000);

    use jobs::Recovery::*;
    let mut ran = vec![];
    let failed = block_on(jobs::recover(false, async |task| {
        ran.push(task);
        if task == Identity {
            Err(Error::Storage)
        } else {
            Ok(())
        }
    }));
    assert_eq!(failed, [Identity]);
    assert_eq!(ran, [Identity, Ownership]);
}

#[edaya_foundation::scenario]
fn bounced_profile_invitation_cannot_be_reported_as_delivered() {
    use edaya_school::domain::{
        Kind,
        notifications::messaging::Medium,
        onboarding::link::{Delivery, Mail},
    };
    let provider = Provider {
        retryable: true,
        ..Default::default()
    };
    let mail = Mail {
        invitation_id: "school-invite".into(),
        actor_kind: Kind::Guardian,
        contact_channel: Medium::Phone,
        phone_method: None,
        invitee_name: "Guardian".into(),
        school_name: "Eden".into(),
        destination: "fixture".into(),
        token: "invitation".into(),
        locale: Default::default(),
        expires_at: now(),
    };
    let recorded = Cell::new(0);
    let status = block_on(delivery::send_profile(
        &provider,
        "school-invite".into(),
        Some(mail),
        async |v| {
            assert_eq!(v.id, "school-invite");
            assert!(v.result == Delivery::Failed);
            recorded.set(recorded.get() + 1);
            Ok::<_, serde_json::Error>(())
        },
    ))
    .unwrap();
    assert_eq!(status, "failed");
    assert_eq!(recorded.get(), 1);
    assert_eq!(
        block_on(delivery::send_profile::<serde_json::Error>(
            &provider,
            "old".into(),
            None,
            async |_| panic!("finished stale mail")
        ))
        .unwrap(),
        "stale"
    );
    assert_eq!(provider.attempts.get(), 2);
}
#[edaya_foundation::scenario]
fn unavailable_channels_do_not_advertise_external_delivery() {
    use edaya_school::domain::communications::{DeliveryMethods, Method};
    let disabled = delivery::methods(
        DeliveryMethods {
            email: true,
            business: vec![Method::Sms],
            invitation: vec![Method::Whatsapp],
        },
        false,
    );
    assert!(!disabled.email && disabled.business.is_empty() && disabled.invitation.is_empty());
    assert!(!delivery::external_preview(
        &json!("push"),
        &json!("account_invitation")
    ));
    assert!(delivery::external_preview(
        &json!("email"),
        &json!("account_invitation")
    ));
}
#[edaya_foundation::scenario]
fn missed_language_projection_does_not_starve_retry_publication() {
    use edaya_application::platform::{Effect::*, tick};
    let mut seen = vec![];
    let mut alarms = vec![];
    block_on(tick(
        async |task| {
            seen.push(task);
            if task == Languages {
                Err(Error::Storage)
            } else {
                Ok(())
            }
        },
        async |delay| {
            alarms.push(delay);
            Ok(())
        },
    ))
    .unwrap();
    assert_eq!(seen, [Signal, Languages, Retries]);
    assert_eq!(alarms, [30000]);
}

#[edaya_foundation::scenario]
fn audit_acknowledgement_waits_for_publication_and_other_accounts_can_progress() {
    for published in [false, true] {
        let host = Provider {
            retryable: published,
            ..Default::default()
        };
        let reply = block_on(identity::execute(
            &host,
            &Call {
                action: "revoke".into(),
                ..Default::default()
            },
        ))
        .unwrap();
        assert_eq!(reply.body["auditProjectionPending"], !published);
        assert_eq!(host.events.borrow().iter().any(|e| e == "ack"), published);
    }
    let mut saved = Vec::new();
    block_on(identity::flush(
        vec![json!("offline"), json!("other")],
        async |event| {
            if event == "offline" {
                Err(STORAGE)
            } else {
                Ok(())
            }
        },
        async |event| {
            saved.push(event);
            Ok::<_, Error>(())
        },
    ))
    .unwrap();
    assert_eq!(saved, [json!("other")]);
}

#[edaya_foundation::scenario]
fn a_retry_after_import_source_delete_failure_acknowledges_only_the_removed_revision() {
    let school = SchoolId::new("eden").unwrap();
    let pending = Cell::new(true);
    let keys = RefCell::new(Vec::new());
    let attempt = |online| {
        block_on(imports::cleanup(
            &school,
            || Ok(pending.get().then(|| ("batch".into(), "old".into()))),
            async |key| {
                keys.borrow_mut().push(key);
                if online { Ok(()) } else { Err(Error::Storage) }
            },
            |id| {
                assert_eq!(id, "old");
                assert!(pending.replace(false));
                Ok(())
            },
        ))
    };
    assert_eq!(attempt(false), Err(Error::Storage));
    assert!(pending.get());
    attempt(true).unwrap();
    attempt(true).unwrap();
    assert_eq!(*keys.borrow(), ["schools/eden/imports/batch/old"; 2]);
}

#[edaya_foundation::scenario]
fn imports_yield_after_a_hundred_steps_even_if_the_clock_stands_still() {
    let remaining = Cell::new(102);
    let drain = || {
        block_on(imports::advance(
            async || {
                if remaining.get() == 0 {
                    return Ok::<_, Error>(imports::Step::Idle);
                }
                remaining.set(remaining.get() - 1);
                Ok(imports::Step::Applied)
            },
            async |_: u32| panic!("no failed rows"),
            now,
        ))
    };
    assert_eq!(drain().unwrap().delay_ms(now()), Some(20));
    assert_eq!(remaining.get(), 2);
    assert_eq!(drain(), Ok(JobOutcome::Complete));
    assert_eq!(remaining.get(), 0);
}

#[edaya_foundation::scenario]
fn slow_imports_yield_between_commits_at_the_time_budget() {
    let elapsed = Cell::new(0);
    let clock =
        || Instant::from_timestamp_millis(now().timestamp_millis() + elapsed.get()).unwrap();
    let result = block_on(imports::advance(
        async || {
            elapsed.set(elapsed.get() + 25);
            Ok::<_, Error>(imports::Step::Applied)
        },
        async |_: u32| panic!("no failed rows"),
        clock,
    ));
    assert_eq!(elapsed.get(), 100);
    assert_eq!(result.unwrap().delay_ms(clock()), Some(20));
}

#[edaya_foundation::scenario]
fn import_recovery_keeps_backoff_and_never_marks_an_unknown_rollback() {
    let retry = block_on(imports::advance(
        async || Ok::<_, Error>(imports::Step::RolledBack(None)),
        async |_: u32| panic!("no attempt id"),
        now,
    ));
    assert_eq!(retry.unwrap().delay_ms(now()), Some(1000));
    let unmarked = block_on(imports::advance(
        async || Ok::<_, Error>(imports::Step::RolledBack(Some(1))),
        async |_| Ok(false),
        now,
    ));
    assert_eq!(unmarked.unwrap().delay_ms(now()), Some(1000));
}

#[edaya_foundation::scenario]
fn unsupported_import_is_rejected_before_parsing_or_storing_bytes() {
    let mut host = Storage {
        rejected: false,
        events: Default::default(),
    };
    let input = Upload {
        batch_id: "a".into(),
        file_id: None,
        kind: ImportKind::Students,
        file_name: "sheet.xls".into(),
    };
    let answer = block_on(imports::submit(
        &mut host,
        &SchoolId::new("eden").unwrap(),
        input,
        vec![1],
    ));
    assert!(matches!(
        answer,
        Err(Error::Conflict("IMPORT_FORMAT_UNSUPPORTED", _))
    ));
    assert_eq!(*host.events.borrow(), ["authorize"]);
}

#[edaya_foundation::scenario]
fn enabled_channels_deliver_once_and_disabled_sms_never_reaches_a_provider() {
    use edaya_school::domain::notifications::dispatch::Send;

    #[derive(Default)]
    struct Capture {
        attempts: RefCell<Vec<String>>,
        receipts: RefCell<Vec<String>>,
    }
    impl DeliveryQuota for Capture {
        async fn reserve(&self, method: &str, _: Option<&str>) -> bool {
            matches!(method, "email" | "whatsapp" | "push")
        }
    }
    impl delivery::DeliveryProvider for Capture {
        type Error = Error;
        async fn send(&self, item: &Send) -> Acknowledgment {
            self.attempts.borrow_mut().push(item.method.clone());
            Acknowledgment::Accepted {
                provider_message_id: item.attempt_id.clone(),
            }
        }
        async fn finish(&self, id: String, _: String, outcome: Acknowledgment) -> Result<()> {
            assert!(matches!(
                outcome,
                Acknowledgment::Accepted { .. } | Acknowledgment::Rejected
            ));
            self.receipts.borrow_mut().push(id);
            Ok(())
        }
    }
    let provider = Capture::default();
    for method in ["email", "whatsapp", "push", "sms"] {
        let item = Send {
            delivery_id: method.into(),
            attempt_id: format!("attempt-{method}"),
            idempotency_key: format!("delivery-{method}"),
            school_id: SchoolId::new("eden").unwrap(),
            method: method.into(),
            provider: (method == "push").then(|| "fcm".into()),
            event: "announcement.published".into(),
            destination: "fixture".into(),
            route: None,
            content: serde_json::from_value(json!({"title":"Meeting","body":"Thursday"})).unwrap(),
        };
        let outcome = block_on(delivery::deliver(&provider, Some(item))).unwrap();
        assert_eq!(outcome, if method == "sms" { "rejected" } else { "sent" });
    }
    assert_eq!(
        block_on(delivery::deliver(&provider, None)).unwrap(),
        "stale"
    );
    assert_eq!(*provider.attempts.borrow(), ["email", "whatsapp", "push"]);
    assert_eq!(
        *provider.receipts.borrow(),
        ["email", "whatsapp", "push", "sms"]
    );
}
