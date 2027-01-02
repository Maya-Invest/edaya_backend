//! The planner and renderer run after the read/claim transaction has closed.
use edaya_application::{
    documents::{self, Claim, DocumentProcessing, DocumentRenderer, Rendered},
    files::BlobStorage,
    jobs::JobOutcome,
    timetable::{self, Snapshot, TimetablePlanning},
};
use edaya_foundation::Database;
use edaya_foundation::{FixtureSql, transaction};
use edaya_school::{
    domain::{
        documents::{Work, files::Attachment},
        timetable::calendar::LessonSession,
        *,
    },
    ports::documents::Documents,
    services::{
        self, documents as papers,
        enrollment::{Change, change},
        timetable::scheduling::{self, Generation},
    },
};
use edaya_sqlite::Store;
use futures_executor::block_on;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};

fn now() -> Instant {
    "2026-09-01T08:30:00Z".parse().unwrap()
}
fn school() -> SchoolId {
    SchoolId::new("eden").unwrap()
}
fn session(repo: &Store<FixtureSql<'_>>) -> Result<services::Session> {
    services::Scope {
        school: &school(),
        policy: &common::policy(&school())?,
        principal: &Principal {
            subject: SubjectId::new("owner")?,
            assurance: Assurance::Verified,
            teacher_scope: None,
        },
        selection: services::Selection {
            kind: Some(Kind::Staff),
            actor_id: Some(ActorId::new("staff-id")?),
            year: Some(YearId::new("y1")?),
        },
        now: now(),
    }
    .authorize(repo)
}
struct School {
    db: RefCell<Database>,
    armed: Cell<bool>,
    rendered: Cell<bool>,
    stale: bool,
}
impl School {
    fn new() -> Result<Self> {
        let db = Database::open_in_memory().unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON").unwrap();
        db.execute_batch(edaya_sqlite::SCHEMA).unwrap();
        let fixtures: Vec<edaya_sqlite::InitialSchool> =
            serde_json::from_str(include_str!("../../backend/fixtures/schools.json")).unwrap();
        fixtures[0].initialize(&FixtureSql(&db))?;
        Ok(Self {
            db: RefCell::new(db),
            armed: Cell::new(false),
            rendered: Cell::new(false),
            stale: false,
        })
    }
    fn local<T>(&self, op: impl FnOnce(&Store<FixtureSql<'_>>) -> Result<T>) -> Result<T> {
        transaction(&mut self.db.borrow_mut(), |tx| {
            op(&Store::open(tx, &school())?)
        })
    }
}

fn generation(repo: &Store<FixtureSql<'_>>) -> Result<Generation> {
    let input = json!({"academicYearId":"y1","classGroupId":"a","startDate":"2027-03-01","endDate":"2027-03-08",
        "placementParameters":{"periodsPerWeekByClassSubjectId":{"literature-a":1}}});
    scheduling::prepare_generation(
        repo,
        &session(repo)?.actor,
        serde_json::from_value(input).unwrap(),
    )
}
impl TimetablePlanning for School {
    type Error = Error;
    fn now(&self) -> Instant {
        now()
    }
    fn next_id(&self) -> String {
        assert!(self.db.borrow().is_autocommit());
        edaya_sqlite::generate_id()
    }
    async fn prepare(&mut self) -> Result<Snapshot> {
        self.local(|repo| timetable::snapshot(generation(repo)?))
    }
    async fn commit(
        &mut self,
        mut revision: Vec<u8>,
        sessions: Vec<&[LessonSession]>,
    ) -> Result<()> {
        if self.stale {
            revision[0] ^= 1;
        }
        let rows = sessions.into_iter().map(|s| s.to_vec()).collect::<Vec<_>>();
        self.local(|repo| timetable::commit(repo, &generation(repo)?, &revision, &rows, now()))
    }
}

#[edaya_foundation::scenario]
fn solver_rejects_stale_revisions_before_replacing_lessons() -> Result<()> {
    let mut host = School::new()?;
    host.stale = true;
    assert!(matches!(
        block_on(timetable::generate(&mut host)),
        Err(Error::Conflict("TIMETABLE_INPUT_CHANGED", _))
    ));
    let count = |host: &School| {
        host.db
            .borrow()
            .query_row(
                "SELECT count(*) FROM lessons WHERE doc->>'$.timetableGenerated'=1",
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap()
    };
    assert_eq!(count(&host), 0);
    host.stale = false;
    let (one, plan) = block_on(timetable::generate(&mut host))?;
    assert!(one);
    assert_eq!(plan.class_groups[0].sessions.len(), 2);
    assert_eq!(count(&host), 2);
    Ok(())
}

#[edaya_foundation::scenario]
fn a_proposal_writes_nothing_and_its_acceptance_writes_the_same_lessons() -> Result<()> {
    let host = School::new()?;
    let request = |extra: serde_json::Value| {
        let mut input = json!({"academicYearId":"y1","classGroupIds":["a"],"startDate":"2027-03-01","endDate":"2027-03-08",
            "options":{"enforceWorkloadFulfillment":true},
            "placementParameters":{"periodsPerWeekByClassSubjectId":{"literature-a":1}}});
        input
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        input
    };
    let plan = |extra| {
        let input = request(extra);
        host.local(|repo| {
            let generation = scheduling::prepare_generation(
                repo,
                &session(repo)?.actor,
                serde_json::from_value(input).unwrap(),
            )?;
            timetable::snapshot(generation)?.plan(now(), edaya_sqlite::generate_id)
        })
    };
    let times = |plan: &edaya_school::domain::timetable::planning::Timetable| {
        plan.class_groups[0]
            .sessions
            .iter()
            .map(|row| (row.class_subject_id.clone(), row.starts_at))
            .collect::<Vec<_>>()
    };
    let proposal = plan(json!({"preview":true}))?;
    let revision = proposal.revision.clone().unwrap();
    let stored: i64 = host
        .db
        .borrow()
        .query_row(
            "SELECT count(*) FROM lessons WHERE doc->>'$.timetableGenerated'=1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(stored, 0);
    let accepted = plan(json!({"expectedRevision":revision}))?;
    assert_eq!(times(&accepted), times(&proposal));
    assert!(accepted.revision.is_none());
    // A week that is too full is listed in a proposal and refused otherwise.
    let crowded =
        json!({"placementParameters":{"periodsPerWeekByClassSubjectId":{"literature-a":900}}});
    let mut preview = crowded.clone();
    preview["preview"] = json!(true);
    assert!(!plan(preview)?.class_groups[0].unmet_workloads.is_empty());
    assert!(matches!(
        plan(crowded),
        Err(Error::Conflict("TIMETABLE_WORKLOAD_UNSATISFIED", _))
    ));
    assert!(matches!(
        plan(json!({"expectedRevision":"another"})),
        Err(Error::Conflict("TIMETABLE_INPUT_CHANGED", _))
    ));
    Ok(())
}

impl BlobStorage for School {
    async fn read(&self, _: &Attachment) -> Result<Vec<u8>> {
        unreachable!()
    }
    async fn write(&self, _: &str, mime: &str, bytes: Vec<u8>) -> Result<()> {
        assert!(self.db.borrow().is_autocommit());
        assert_eq!(mime, "application/pdf");
        assert_eq!(bytes, b"%PDF-fixture");
        self.rendered.set(true);
        Ok(())
    }
    async fn delete(&self, _: &str) -> Result<()> {
        unreachable!()
    }
}
impl DocumentRenderer for School {
    fn data_uri(&self, _: &str, _: &[u8]) -> String {
        unreachable!()
    }
    async fn pdf(&self, _: &Value) -> Rendered<Vec<u8>> {
        assert!(self.armed.get());
        assert!(self.db.borrow().is_autocommit());
        Ok(b"%PDF-fixture".to_vec())
    }
}
impl DocumentProcessing for School {
    type Error = Error;
    fn storage(&self) -> &impl BlobStorage {
        self
    }
    async fn claim(&self) -> Result<Claim> {
        self.local(|repo| documents::claim(repo, now()))
    }
    async fn ensure_recovery(&self) -> Result<()> {
        self.armed.set(true);
        Ok(())
    }
    async fn finish(&self, work: Work, output: Rendered<Attachment>) -> Result<()> {
        assert!(self.rendered.get());
        self.local(|repo| {
            assert!(papers::finish(repo, work, output, now())?);
            Ok(())
        })
    }
}
#[edaya_foundation::scenario]
fn render_runs_between_committed_claim_and_completion() -> Result<()> {
    let host = School::new()?;
    host.local(|repo|{
        let s=session(repo)?;
        change(repo,&s.actor,Change::Enroll(serde_json::from_value(json!({"studentId":"s1","classGroupId":"a","id":"e1"})).unwrap()),now())?;
        let input=json!({"id":"cert","requestId":"one","sourceId":"e1","templateKey":"schooling-certificate.v1"});
        papers::issue(repo,&s,serde_json::from_value(input).unwrap(),false,now())?;
        Ok(())
    })?;
    assert_eq!(block_on(documents::advance(&host))?, JobOutcome::Continue);
    assert_eq!(block_on(documents::advance(&host))?, JobOutcome::Complete);
    host.local(|repo| {
        assert_eq!(repo.packet("cert")?.unwrap().projection.status, "ready");
        Ok(())
    })
}

use edaya_foundation::common;

fn issue_input(id: &str) -> Value {
    json!({"id":"cert","requestId":id,"sourceId":"e1","templateKey":"schooling-certificate.v1"})
}

fn placed() -> Result<School> {
    let host = School::new()?;
    host.local(|repo| {
        let actor = session(repo)?.actor;
        change(
            repo,
            &actor,
            Change::Enroll(
                serde_json::from_value(json!({"studentId":"s1","classGroupId":"a","id":"e1"}))
                    .unwrap(),
            ),
            now(),
        )?;
        Ok(())
    })?;
    Ok(host)
}

#[edaya_foundation::scenario]
fn batch_denials_are_local_but_a_late_storage_failure_reverts_issuance_and_receipts() -> Result<()>
{
    let host = placed()?;
    let run = |items: Value| {
        host.local(|repo| {
            let batch = serde_json::from_value(
                json!({"requestId":"batch","templateKey":"schooling-certificate.v1","items":items}),
            )
            .unwrap();
            papers::issue_batch(repo, &session(repo)?, batch, now())
        })
    };
    for invalid in [json!([]), Value::Array(vec![issue_input("a"); 51])] {
        assert_eq!(
            run(invalid).err(),
            Some(Error::Invalid("Invalid document batch"))
        );
    }
    host.db.borrow().execute_batch("CREATE TRIGGER stop_second BEFORE INSERT ON documents WHEN (SELECT count(*) FROM documents)>0 BEGIN SELECT RAISE(ABORT,'stop'); END;").unwrap();
    let counts = || {
        host.db
            .borrow()
            .query_row(
                "SELECT (SELECT count(*) FROM documents),(SELECT count(*) FROM command_receipts)",
                [],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
            )
            .unwrap()
    };
    let before = counts();
    assert_eq!(
        run(json!([issue_input("a"), issue_input("b")])).err(),
        Some(Error::Storage)
    );
    assert_eq!(counts(), before);
    host.db
        .borrow()
        .execute_batch("DROP TRIGGER stop_second")
        .unwrap();
    let items = json!([{"sourceId":"missing","requestId":"missing"},issue_input("a")]);
    let rows = run(items.clone())?;
    assert!(rows[0].outcome.is_err());
    assert!(rows[1].outcome.is_ok());
    assert_ne!(rows[1].outcome, Ok("cert".into()));
    let replay = run(items)?;
    assert_eq!(rows[1].outcome, replay[1].outcome);
    assert_eq!(counts().0, before.0 + 1);
    Ok(())
}

#[edaya_foundation::scenario]
fn document_and_pending_notices_share_the_completion_commit() -> Result<()> {
    let host = placed()?;
    let job = host.local(|repo| {
        papers::issue(
            repo,
            &session(repo)?,
            serde_json::from_value(issue_input("one")).unwrap(),
            false,
            now(),
        )?;
        papers::claim(repo, now())?.ok_or(Error::Storage)
    })?;
    assert!(matches!(
        host.local(|repo| documents::claim(repo, now()))?,
        Claim::Pending
    ));
    host.db.borrow().execute_batch("INSERT INTO command_receipts VALUES ('notice','notice','{}');
        INSERT INTO command_outbox(scope,event,resource) VALUES('notice','report_card.revised','cert');
        CREATE TRIGGER reject_notice BEFORE UPDATE ON command_outbox BEGIN SELECT RAISE(ABORT,'stop'); END;").unwrap();
    let mut file = job.file.clone();
    file.checksum = Some("a".repeat(64));
    file.size_bytes = 8;
    let complete = || host.local(|repo| papers::finish(repo, job.clone(), Ok(file.clone()), now()));
    let state = || {
        host.db.borrow().query_row("SELECT state,processed_at IS NOT NULL FROM documents,command_outbox WHERE documents.id='cert' AND scope='notice'",[],|r|Ok((r.get::<_,String>(0)?,r.get::<_,i64>(1)? != 0))).unwrap()
    };
    assert_eq!(complete(), Err(Error::Storage));
    assert_eq!(state(), ("rendering".into(), false));
    host.db
        .borrow()
        .execute_batch("DROP TRIGGER reject_notice")
        .unwrap();
    assert!(complete()?);
    assert_eq!(state(), ("ready".into(), true));
    assert!(!complete()?);
    Ok(())
}

#[edaya_foundation::scenario]
fn suspended_or_mismatched_policy_cannot_reach_a_school_command() -> Result<()> {
    let host = School::new()?;
    let id = school();
    let principal = Principal {
        subject: SubjectId::new("owner")?,
        assurance: Assurance::Verified,
        teacher_scope: None,
    };
    let mut policy = common::policy(&id)?;
    policy.active = false;
    let scope = || services::Scope {
        school: &id,
        principal: &principal,
        selection: services::Selection {
            kind: Some(Kind::Staff),
            actor_id: Some(ActorId::new("staff-id").unwrap()),
            year: None,
        },
        policy: &policy,
        now: now(),
    };
    host.local(|repo| {
        assert_eq!(
            scope().command(repo, |_| -> Result<()> { panic!("unauthorized write") }),
            Err(Error::Suspended)
        );
        assert!(!scope().capabilities(repo)?.active);
        assert_eq!(scope().manager(repo)?.school_id, id);
        Ok(())
    })?;
    policy.school_id = SchoolId::new("other")?;
    host.local(|repo| {
        let access = services::Scope {
            school: &id,
            principal: &principal,
            policy: &policy,
            selection: Default::default(),
            now: now(),
        };
        assert_eq!(access.authorize(repo).err(), Some(Error::Forbidden));
        Ok(())
    })
}

#[edaya_foundation::scenario]
fn calendar_creation_generates_a_short_name_and_edits_keep_it() -> Result<()> {
    use edaya_application::entities::save_calendar;
    use edaya_school::domain::academics::academic::{Resource, Save};
    let host = School::new()?;
    host.db.borrow().execute("UPDATE profiles SET doc=json_set(doc,'$.grants[#]',json(?)) WHERE actor='staff-id'",
     [json!({"permission":"SCHOOL_CONFIGURE","source":"manual","scopes":[{"kind":"school"}]}).to_string()]).unwrap();
    let save = |name: &str| {
        host.local(|repo| {
            let value = json!({"id":"pd2","schoolId":"untrusted","name":name,"academicYearId":"y1",
             "dayOfWeek":"monday","order":2,"startTime":"09:00","endTime":"10:00"});
            let Save::Definition(definition) = save_calendar(
                repo,
                &session(repo)?.actor,
                Resource::Definition,
                true,
                value,
                now(),
            )?
            else {
                panic!("wrong calendar record")
            };
            assert_eq!(definition.school_id, school());
            assert!(definition.is_teaching_slot);
            Ok(definition.short_name)
        })
    };
    assert_eq!(save("Monday 2")?.as_deref(), Some("Monday 2"));
    assert_eq!(save("New label")?.as_deref(), Some("Monday 2"));
    Ok(())
}

#[edaya_foundation::scenario]
fn revoked_teacher_codes_reject_the_command_before_selecting_a_profile() -> Result<()> {
    let host = School::new()?;
    let mut policy = common::policy(&school())?;
    policy.teacher_codes = false;
    host.local(|repo| {
        let principal = Principal {
            subject: SubjectId::new("t-account")?,
            assurance: Assurance::Standard,
            teacher_scope: Some(TeacherScope {
                school_id: school(),
                teacher_id: ActorId::new("teacher-id")?,
            }),
        };
        let scope = services::Scope {
            school: &school(),
            policy: &policy,
            principal: &principal,
            selection: Default::default(),
            now: now(),
        };
        assert_eq!(
            scope.command(repo, |_| -> Result<()> { panic!("revoked school command") }),
            Err(Error::Unauthorized)
        );
        Ok(())
    })
}

#[edaya_foundation::scenario]
fn notification_recovery_signals_before_optional_cleanup() -> Result<()> {
    use edaya_application::jobs::notification_tick;
    let host = School::new()?;
    for days in [None, Some(0), Some(30)] {
        let events = RefCell::new(Vec::new());
        let result = block_on(notification_tick(
            days,
            async || {
                events.borrow_mut().push("signal");
                Ok(())
            },
            async |retention| {
                events.borrow_mut().push("expire");
                host.local(|repo| {
                    services::read_models::projections::expire_delivery_details(
                        repo,
                        now(),
                        retention,
                    )
                })
            },
        ))?;
        assert_eq!(result, JobOutcome::Complete);
        let expected = if days == Some(30) {
            vec!["signal", "expire"]
        } else {
            vec!["signal"]
        };
        assert_eq!(events.into_inner(), expected);
    }
    Ok(())
}
