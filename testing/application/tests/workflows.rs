//! Direct workflows, including failures between independent commits.
#[path = "common/provision.rs"]
mod provision;
use edaya_application::onboarding;
use edaya_foundation::Database;
use edaya_foundation::{FixtureSql, transaction};
use edaya_platform::ports::{Tenants, onboarding::Admissions};
use edaya_school::{domain::*, services, services::enrollment::Change};
use edaya_sqlite::{Store, platform::PlatformStore};
use futures_executor::block_on;
use provision::{Host, Stop, clock, db, user};
use serde_json::json;
fn host_fixture() -> Result<(Host, onboarding::Submission)> {
    let host = Host::new()?;
    let submission = host
        .submission(&serde_json::from_str(include_str!("../fixtures/provision.json")).unwrap())?;
    Ok((host, submission))
}

fn count(db: &Database, table: &str) -> i64 {
    db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}
#[edaya_foundation::scenario]
fn recover_between_independent_commits() -> Result<()> {
    for stop in [Stop::Rejected, Stop::LostReply, Stop::Ready, Stop::Publish] {
        let (mut host, input) = host_fixture()?;
        let p = user("creator");
        let id = input.command.registration.id.clone().unwrap();
        host.stop = stop;
        let again = serde_json::from_value(serde_json::to_value(&input).unwrap()).unwrap();
        let failure = block_on(onboarding::create(&mut host, &p, None, input)).err();
        assert_eq!(
            failure,
            Some(if stop == Stop::Rejected {
                Error::Forbidden
            } else {
                Error::Storage
            })
        );
        let repo = PlatformStore::new(FixtureSql(&host.platform));
        assert!(repo.tenant(&id)?.is_none());
        assert_eq!(
            repo.reservation(None, Some(&id))?.is_some(),
            stop != Stop::Rejected
        );
        host.stop = Stop::None;
        let created = block_on(onboarding::create(&mut host, &p, None, again))?;
        assert_eq!(
            created.result.unwrap().replayed.unwrap_or(false),
            stop != Stop::Rejected
        );
        assert_eq!(count(&host.school, "school"), 1);
        assert_eq!(count(&host.school, "classes"), 2);
        assert_eq!(count(&host.school, "provisioning_receipts"), 1);
        assert_eq!(count(&host.platform, "integrations"), 1);
        assert!(
            PlatformStore::new(FixtureSql(&host.platform))
                .reservation(None, Some(&id))?
                .is_none()
        );
    }
    Ok(())
}

fn billing_school(fees: &[&str]) -> Result<Database> {
    use edaya_school::ports::finance::Finance;
    use edaya_sqlite::partition::{Owner, SCHOOL_PROJECTIONS, WATCH};
    let db = db(Owner::School.schema());
    db.execute_batch(SCHOOL_PROJECTIONS).unwrap();
    // WATCH emits one trigger per line. The full batch exceeds Miniflare's SQL size limit.
    for trigger in WATCH.lines() {
        db.execute_batch(trigger).unwrap();
    }
    let fixtures: Vec<edaya_sqlite::InitialSchool> =
        serde_json::from_str(include_str!("../../backend/fixtures/schools.json")).unwrap();
    fixtures[0].initialize(&FixtureSql(&db))?;
    let repo = Store::open(FixtureSql(&db), &SchoolId::new("eden")?)?;
    for id in fees {
        repo.save_service(
            &serde_json::from_value(json!({
                "id":id,"schoolId":"eden","academicYearId":"y1","name":id,"shortName":id,
                "category":"general","autoBilling":{"mode":"all"},"billingKind":"one_time",
                "defaultPrice":500,"currency":"USD","billingTerms":{"kind":"one_time"},
                "status":"active","createdAt":clock()
            }))
            .unwrap(),
        )?;
    }
    Ok(db)
}

fn place(db: &Database, cmd: Change) -> Result<Enrollment> {
    let school = SchoolId::new("eden")?;
    edaya_foundation::atomic(db, |tx| {
        let repo = Store::open(FixtureSql(tx), &school)?;
        let session = services::Scope {
            school: &school,
            policy: &common::policy(&school)?,
            principal: &user("owner"),
            selection: services::Selection {
                kind: Some(Kind::Staff),
                actor_id: Some(ActorId::new("staff-id")?),
                year: None,
            },
            now: clock(),
        }
        .authorize(&repo)?;
        services::enrollment::change(&repo, &session.actor, cmd, clock())
    })
}

fn enroll(db: &Database) -> Result<Enrollment> {
    place(
        db,
        Change::Enroll(
            serde_json::from_value(json!({"studentId":"s1","classGroupId":"a","id":"e1"})).unwrap(),
        ),
    )
}

#[edaya_foundation::scenario]
fn enrollment_replay_preserves_the_wake_and_a_new_transition_during_delivery() -> Result<()> {
    use edaya_application::jobs::{BillingWake, JobOutcome, wake_billing};
    use edaya_sqlite::Sql;
    struct Host {
        db: Database,
        deliveries: std::cell::Cell<u32>,
    }
    impl BillingWake for Host {
        type Error = Error;
        fn pending(&self) -> Result<Option<String>> {
            Ok(FixtureSql(&self.db)
                .documents(
                    "SELECT CAST(token AS TEXT) AS doc FROM object_jobs WHERE kind='billing'",
                    &[],
                )?
                .pop())
        }
        async fn notify(&self) -> Result<bool> {
            self.deliveries.set(self.deliveries.get() + 1);
            if self.deliveries.get() == 1 {
                // The original wake is in flight when the placement ends.
                place(&self.db, Change::Close(serde_json::from_value(
                    json!({"enrollmentId":"e1","endReason":"withdrawn","endedAt":"2026-11-01T08:30:00Z"})
                ).unwrap()))?;
            }
            Ok(true)
        }
        fn acknowledge(&self, token: &str) -> Result<()> {
            FixtureSql(&self.db).execute(
                "DELETE FROM object_jobs WHERE kind='billing' AND token=?",
                &[token],
            )
        }
    }
    let host = Host {
        db: billing_school(&["supplies", "meals"])?,
        deliveries: Default::default(),
    };
    let runs = || {
        [
            count(
                &host.db,
                "fee_runs WHERE fee='supplies' AND doc->>'$.trigger'='enrollment_changed'",
            ),
            count(
                &host.db,
                "fee_runs WHERE fee='meals' AND doc->>'$.trigger'='enrollment_changed'",
            ),
        ]
    };
    enroll(&host.db)?;
    let original = host.pending()?.unwrap();
    enroll(&host.db)?;
    assert_eq!(runs(), [1, 1]);
    assert_eq!(host.pending()?.as_ref(), Some(&original));
    assert_eq!(block_on(wake_billing(&host))?, JobOutcome::Complete);
    assert_ne!(host.pending()?.unwrap(), original);
    assert_eq!(runs(), [2, 2]);
    assert_eq!(block_on(wake_billing(&host))?, JobOutcome::Complete);
    assert_eq!(host.pending()?, None);
    assert_eq!(host.deliveries.get(), 2);
    Ok(())
}

#[edaya_foundation::scenario]
fn failed_notification_rolls_back_placement_billing_and_wake_before_retry() -> Result<()> {
    let db = billing_school(&["fee"])?;
    // A pending guardian notice makes the last step of the placement transaction write.
    db.execute_batch(r#"
        INSERT INTO incidents(doc) VALUES('{"id":"event","schoolId":"eden","title":"Award",
            "description":"Class award","date":"2026-10-30T10:00:00Z","kind":"positive",
            "reporterId":"staff-id","status":"open","createdAt":"2026-10-30T10:00:00Z",
            "updatedAt":"2026-10-30T10:00:00Z"}');
        INSERT INTO incident_participants(doc) VALUES('{"id":"recipient","incidentId":"event",
            "studentId":"s1","role":"subject","createdAt":"2026-10-30T10:00:00Z"}');
        INSERT INTO command_receipts VALUES('notice','notice','{}');
        INSERT INTO command_outbox(scope,event,resource) VALUES('notice','incident.recorded','recipient');
        CREATE TRIGGER reject_notice AFTER UPDATE ON command_outbox
            WHEN NEW.scope='notice' AND EXISTS(SELECT 1 FROM fee_runs)
            AND EXISTS(SELECT 1 FROM notification_outbox)
            BEGIN SELECT RAISE(ABORT,'stop'); END;
    "#).unwrap();
    let counts = || {
        [
            count(&db, "enrollments"),
            count(&db, "fee_runs"),
            count(&db, "object_jobs WHERE kind='billing'"),
            count(&db, "message_deliveries"),
            count(&db, "notification_outbox"),
            count(&db, "command_outbox WHERE processed_at IS NOT NULL"),
        ]
    };
    assert_eq!(enroll(&db).err(), Some(Error::Storage));
    assert_eq!(counts(), [0; 6]);
    db.execute_batch("DROP TRIGGER reject_notice").unwrap();
    enroll(&db)?;
    assert_eq!(counts(), [1; 6]);
    enroll(&db)?;
    assert_eq!(counts(), [1; 6]);
    Ok(())
}

#[edaya_foundation::scenario]
fn failed_billing_rolls_back_placement() -> Result<()> {
    let school = SchoolId::new("eden")?;
    let db = billing_school(&["fee"])?;
    db.execute_batch("CREATE TRIGGER stop_billing BEFORE INSERT ON fee_runs BEGIN SELECT RAISE(ABORT,'stop'); END;").unwrap();
    let before = count(&db, "enrollments");
    assert_eq!(enroll(&db).err(), Some(Error::Storage));
    assert_eq!(count(&db, "enrollments"), before);
    db.execute_batch("DROP TRIGGER stop_billing").unwrap();
    enroll(&db)?;
    assert_eq!(count(&db, "enrollments"), before + 1);
    assert_eq!(count(&db, "fee_runs"), 1);
    // Fail after advancing the run, then record the failure in a fresh commit.
    let db = std::cell::RefCell::new(db);
    let wakes = std::cell::RefCell::new(Vec::new());
    use edaya_application::jobs::{self, OwnerJob};
    block_on(jobs::run_owner(
        OwnerJob::Finance,
        async |step| {
            transaction(&mut db.borrow_mut(), |tx| {
                let repo = Store::open(tx, &school)?;
                step.execute(&repo, clock())?;
                Err(Error::Storage)
            })
        },
        async |failed| {
            assert!(db.borrow().is_autocommit());
            assert_eq!(count(&db.borrow(), "fee_charges"), 0);
            transaction(&mut db.borrow_mut(), |tx| {
                failed.record(&Store::open(tx, &school)?, clock())
            })
        },
        clock,
        async |delay| {
            wakes.borrow_mut().push(delay);
            Ok(())
        },
    ))?;
    assert_eq!(*wakes.borrow(), vec![1000]);
    let status: String = db
        .borrow()
        .query_row("SELECT doc->>'$.status' FROM fee_runs", [], |r| r.get(0))
        .unwrap();
    assert_eq!(status, "failed");
    Ok(())
}

#[edaya_foundation::scenario]
fn onboarding_checks_assurance_before_reserving_a_school() -> Result<()> {
    let (mut host, input) = host_fixture()?;
    host.strong = true;
    let id = input.command.registration.id.clone().unwrap();
    assert_eq!(
        block_on(onboarding::create(&mut host, &user("creator"), None, input)).err(),
        Some(Error::Forbidden)
    );
    assert!(
        PlatformStore::new(FixtureSql(&host.platform))
            .reservation(None, Some(&id))?
            .is_none()
    );
    assert_eq!(count(&host.school, "school"), 0);
    Ok(())
}

impl edaya_application::access::Directory for Host {
    type Error = Error;
    async fn candidates(&self, p: &Principal) -> Result<Vec<SchoolId>> {
        services::candidate_schools(&PlatformStore::new(FixtureSql(&self.platform)), p)
    }
    async fn live_profiles(&self, p: &Principal, schools: Vec<SchoolId>) -> Result<Vec<Identity>> {
        let mut profiles = vec![];
        for id in schools {
            let store = Store::open(FixtureSql(&self.school), &id)?;
            profiles.extend(services::identities(&store, p, clock())?);
        }
        Ok(profiles)
    }
}

#[edaya_foundation::scenario]
fn unpublished_school_stays_hidden_until_replay() -> Result<()> {
    let (mut host, input) = host_fixture()?;
    let p = user("creator");
    let id = input.command.registration.id.clone().unwrap();
    let replay = serde_json::from_value(serde_json::to_value(&input).unwrap()).unwrap();
    host.stop = Stop::Publish;
    assert_eq!(
        block_on(onboarding::create(&mut host, &p, None, input)).err(),
        Some(Error::Storage)
    );
    assert!(block_on(edaya_application::access::discover(&host, &p))?.is_empty());
    host.stop = Stop::None;
    block_on(onboarding::create(&mut host, &p, None, replay))?;
    let profiles = block_on(edaya_application::access::discover(&host, &p))?;
    assert_eq!(profiles.len(), 1);
    assert_eq!(profiles[0].school_id, id);
    Ok(())
}

use edaya_foundation::common;

#[edaya_foundation::scenario]
fn failed_admin_attempts_are_audited_after_rollback() -> Result<()> {
    let mut db = db(edaya_sqlite::platform::SCHEMA);
    let p = user("operator");
    for error in [
        Error::Unauthorized,
        Error::Forbidden,
        Error::Suspended,
        Error::Storage,
    ] {
        let result: Result<()> = transaction(&mut db, |_| Err(error));
        let store = PlatformStore::new(FixtureSql(&db));
        use edaya_application::platform::{Audit, Operation};
        let completion = block_on(Operation::Invitations.complete(
            result,
            Audit {
                repo: &store,
                action: Some((p.subject.clone(), "administration.updateSettings")),
                at: clock(),
            },
            true,
            async |_| -> Result<()> { panic!("published a rolled-back change") },
            async |_| -> Result<()> { panic!("scheduled a rolled-back change") },
        ))?;
        assert!(completion.outcome.is_err());
        assert!(!completion.audit_failed);
    }
    let outcomes: String = db
        .query_row(
            "SELECT group_concat(outcome) FROM (SELECT outcome FROM platform_audit ORDER BY rowid)",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(outcomes, "denied,denied,failed");
    Ok(())
}

#[edaya_foundation::scenario]
fn a_committed_language_change_preserves_success_and_wakes_recovery_on_publication_failure()
-> Result<()> {
    use edaya_application::platform::{Audit, Effect, Operation};
    let db = db(edaya_sqlite::platform::SCHEMA);
    let store = PlatformStore::new(FixtureSql(&db));
    let wake = std::cell::Cell::new(None);
    let committed = block_on(Operation::Language.complete(
        Ok("saved"),
        Audit {
            repo: &store,
            action: None,
            at: clock(),
        },
        false,
        async |effect| {
            assert!(db.is_autocommit());
            assert_eq!(effect, Effect::Languages);
            Err(Error::Storage)
        },
        async |delay| {
            wake.set(Some(delay));
            Ok(())
        },
    ))?;
    assert_eq!(committed.outcome?, "saved");
    assert_eq!(wake.get(), Some(30_000));
    Ok(())
}

#[edaya_foundation::scenario]
fn slow_confirmation_rearms_work_even_if_the_recovery_alarm_already_fired() -> Result<()> {
    use edaya_application::school::{Action, Effect, Operation};
    let confirm = Operation {
        action: Action::Import,
        public: true,
        query: false,
    };
    for mail in [false, true] {
        // Model a confirmation taking longer than the initial recovery alarm.
        let mut pending = confirm.recovery_ms(mail);
        assert_eq!(pending.take(), Some(200));
        block_on(confirm.after_commit(mail, async |effect| -> Result<()> {
            if effect == Effect::WakeImport {
                pending = Some(1);
            } else {
                assert!(pending.is_some(), "must rearm before other network effects");
            }
            Ok(())
        }))?;
        assert_eq!(pending, Some(1));
    }
    let upload = Operation {
        public: false,
        ..confirm
    };
    block_on(upload.after_commit(true, async |_| -> Result<()> {
        panic!("upload authorization must not start a batch")
    }))?;
    Ok(())
}

#[edaya_foundation::scenario]
fn school_publication_intent_depends_on_the_completed_operation() -> Result<()> {
    use edaya_application::school::{Action, Effect, Operation};
    for (action, query, mail, expected) in [
        (
            Action::Link,
            false,
            true,
            vec![
                Effect::Signal,
                Effect::CheckProjection,
                Effect::PublishMembership,
            ],
        ),
        (
            Action::Invitation,
            false,
            false,
            vec![Effect::CheckProjection, Effect::PublishInvitations],
        ),
        (Action::Other, true, true, vec![Effect::CheckProjection]),
        (
            Action::EditTeacher,
            false,
            true,
            vec![Effect::CheckProjection],
        ),
    ] {
        let operation = Operation {
            action,
            public: true,
            query,
        };
        let mut emitted = vec![];
        block_on(operation.after_commit(mail, async |effect| -> Result<()> {
            emitted.push(effect);
            Ok(())
        }))?;
        assert_eq!(emitted, expected);
    }
    Ok(())
}

#[edaya_foundation::scenario]
fn resuming_an_existing_school_reuses_calendar_ids_and_rejects_diverging_wizard_data() -> Result<()>
{
    let (mut host, input) = host_fixture()?;
    let principal = user("creator");
    let original = block_on(onboarding::create(&mut host, &principal, None, input))?
        .result
        .unwrap();
    let school = original.school_id.as_str();
    let mut fixture: serde_json::Value =
        serde_json::from_str(include_str!("../fixtures/provision.json")).unwrap();
    fixture["requestId"] = json!("49450332-f94e-4ddd-987f-32b85c40bcdb");
    let resume = |host: &mut Host, subject: &str, data: &serde_json::Value| {
        let submission = host.submission(data)?;
        block_on(onboarding::create(
            host,
            &user(subject),
            Some(school),
            submission,
        ))
    };
    assert_eq!(
        resume(&mut host, "another", &fixture).err(),
        Some(Error::Forbidden)
    );
    for (key, value, code) in [
        (
            "academicYearEnd",
            "2027-07-04",
            "ACADEMIC_CALENDAR_CONFLICT",
        ),
        (
            "academicYearLabel",
            "Second year",
            "ACADEMIC_YEAR_ALREADY_PUBLISHED",
        ),
    ] {
        let mut changed = fixture.clone();
        changed["school"][key] = json!(value);
        assert!(
            matches!(resume(&mut host,"creator",&changed),Err(Error::Conflict(actual,_)) if actual==code)
        );
    }
    let mut changed = fixture.clone();
    changed["school"]["periods"][0]["label"] = json!("Renamed");
    assert!(matches!(
        resume(&mut host, "creator", &changed),
        Err(Error::Conflict("ACADEMIC_CALENDAR_CONFLICT", _))
    ));
    assert_eq!(count(&host.school, "provisioning_receipts"), 1);
    // Readiness is a barrier only during first publication of a school.
    host.stop = Stop::Ready;
    let resumed = resume(&mut host, "creator", &fixture)?.result.unwrap();
    assert_eq!(resumed.year_id, original.year_id);
    assert_eq!(resumed.period_id, original.period_id);
    assert!(resumed.structure.is_none());
    assert_eq!(count(&host.school, "classes"), 2);
    assert_eq!(count(&host.school, "academic_periods"), 1);
    assert_eq!(count(&host.school, "provisioning_receipts"), 2);
    assert_eq!(count(&host.platform, "integrations"), 1);
    Ok(())
}
