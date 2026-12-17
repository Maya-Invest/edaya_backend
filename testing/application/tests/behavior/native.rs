//! In-process driving adapter. No router, HTTP server, Worker or mocks of
//! application services. All writes use the real SQLite repositories.
use super::{
    Driver, Failure, Op, Reply, Role,
    provision::{Host, Stop, clock, db, user},
};
use edaya_application::{
    entities, onboarding,
    school::{Action, Operation},
};
use edaya_platform::{
    domain::Change as PolicyChange,
    services::{Platform, policies},
};
use edaya_school::{
    domain::{communications::conversation::Command, school_life::attendance::Action as Mark, *},
    services::{
        Scope, Selection, Session,
        academics::teaching,
        assessments,
        communications::conversation::Conversations,
        documents,
        enrollment::{self, Change},
        finance::{self, views},
        school_life::attendance,
        timetable::{calendar, scheduling},
    },
};
use edaya_sqlite::{Store, platform::PlatformStore};
use edaya_sqlite_native::{Native, transaction};
use futures_executor::block_on;
use rusqlite::Connection;
use serde_json::{Value, from_value, json};
use tempfile::TempDir;

#[path = "native/storage.rs"]
mod storage;
pub struct Sqlite {
    bucket: storage::Bucket,
    offset: i64,
    accounts: Connection,
    config: edaya_identity::services::Config,
    school: Connection,
    platform: Connection,
    files: TempDir,
    creation: Option<Host>,
}

impl Sqlite {
    pub fn new(school: Value, platform: Value) -> Self {
        let files = tempfile::tempdir().unwrap();
        let connection = Connection::open(files.path().join("school.db")).unwrap();
        connection.execute_batch("PRAGMA foreign_keys=ON").unwrap();
        connection.execute_batch(edaya_sqlite::SCHEMA).unwrap();
        from_value::<edaya_sqlite::InitialSchool>(school)
            .unwrap()
            .initialize(&Native(&connection))
            .unwrap();
        let directory = db(edaya_sqlite::platform::SCHEMA);
        from_value::<edaya_sqlite::platform::InitialPlatform>(platform)
            .unwrap()
            .initialize(&Native(&directory))
            .unwrap();
        let accounts = Connection::open(files.path().join("account.db")).unwrap();
        accounts
            .execute_batch(edaya_sqlite::identity::SCHEMA)
            .unwrap();
        Self {
            bucket: Default::default(),
            offset: 0,
            accounts,
            config: super::account::config(),
            school: connection,
            platform: directory,
            files,
            creation: None,
        }
    }

    fn execute(&mut self, role: Role, op: Op, body: Value) -> Result<Value> {
        if op == Op::Provision {
            let host = self.creation.get_or_insert_with(|| Host::new().unwrap());
            let input = host.submission(&body)?;
            let outcome = block_on(onboarding::create(host, &user("creator"), None, input));
            host.stop = Stop::None;
            let made = outcome?;
            return Ok(json!(made.result.ok_or(Error::Storage)?));
        }
        use Op::*;
        if matches!(
            op,
            InviteSchool | ChangeInvite | Invites | MailClaim | MailComplete | Review | Admit
        ) {
            use edaya_platform::{
                domain::onboarding::invitation::Command,
                services::onboarding::{claims, invitation},
            };
            return transaction(&mut self.platform, |tx| {
                let store = PlatformStore::new(tx);
                let vault = edaya_crypto::invitation::Security(Some("test"));
                let service = || {
                    invitation::Invitations::open(
                        &store,
                        &user("auditor"),
                        None,
                        op != Invites,
                        clock(),
                    )
                };
                Ok(match op {
                    InviteSchool => json!(
                        service()?.execute(Command::Issue(from_value(body).unwrap()), &vault)?
                    ),
                    ChangeInvite => {
                        json!(service()?.execute(Command::Act(from_value(body).unwrap()), &vault)?)
                    }
                    Invites => json!({"items":service()?.list(from_value(body).unwrap())?}),
                    MailClaim => json!(invitation::claim(&store, &vault, clock())?),
                    MailComplete => {
                        invitation::complete(&store, from_value(body).unwrap())?;
                        Value::Null
                    }
                    Review => json!(claims::review(
                        &store,
                        body.as_str().unwrap(),
                        false,
                        clock()
                    )?),
                    Admit => {
                        assert!(
                            claims::accept(&store, from_value(body).unwrap(), clock())?.is_none()
                        );
                        Value::Null
                    }
                    _ => unreachable!(),
                })
            });
        }
        if op == Op::SetActive {
            return transaction(&mut self.platform, |tx| {
                let store = PlatformStore::new(tx);
                Platform::open(&store, &user("admin"))?
                    .change(PolicyChange::School(from_value(body).unwrap()), clock())?;
                Ok(Value::Null)
            });
        }
        let school = SchoolId::new("eden")?;
        let policy =
            policies::published_policy(&PlatformStore::new(Native(&self.platform)), &school)?;
        let (subject, kind, id, year) = match role {
            Role::Staff => ("owner", Kind::Staff, "staff-id", None),
            Role::NextYear => ("owner", Kind::Staff, "staff-id", Some("y2")),
            Role::Teacher => ("t-account", Kind::Teacher, "teacher-id", Some("y1")),
            Role::Guardian => ("owner", Kind::Guardian, "guardian-id", None),
        };
        let principal = user(subject);
        let scope = || {
            Ok(Scope {
                school: &school,
                policy: &policy,
                principal: &principal,
                selection: Selection {
                    kind: Some(kind),
                    actor_id: Some(ActorId::new(id)?),
                    year: year.map(YearId::new).transpose()?,
                },
                now: clock(),
            })
        };
        if matches!(op, FinishSignature | FinishAsset) {
            return storage::finish(&mut self.school, &self.bucket, scope, op, body);
        }
        transaction(&mut self.school, |tx| {
            apply(&Store::open(tx, &school)?, scope()?, op, body)
        })
    }
}

fn apply(repo: &Store<Native<'_>>, scope: Scope<'_>, op: Op, body: Value) -> Result<Value> {
    use Op::*;
    let operation = Operation {
        action: match op {
            Op::Enroll | Op::Promote => Action::Placement,
            Op::Issue | Op::Batch => Action::Issue,
            _ => Action::Other,
        },
        public: true,
        query: matches!(
            op,
            TeacherHistory
                | StudentHistory
                | ClassSchedule
                | TeacherSchedule
                | Op::Roster
                | Op::Sheet
                | Op::Balance
                | Op::Thread
                | Op::Document
                | Op::Resources
        ),
    };
    operation.on_primary(repo, clock(), || {
        operation.execute(repo, scope, |s| run(repo, s, op, body))
    })
}

impl Driver for Sqlite {
    fn concurrent_enrollments(&mut self, requests: [Value; 2]) -> [Reply; 2] {
        let school = SchoolId::new("eden").unwrap();
        let policy =
            policies::published_policy(&PlatformStore::new(Native(&self.platform)), &school)
                .unwrap();
        let start = std::sync::Barrier::new(2);
        let path = self.files.path().join("school.db");
        std::thread::scope(|threads| {
            let handles = requests.map(|body| {
                let (school, policy, start, path) = (&school, &policy, &start, &path);
                threads.spawn(move || {
                    let mut db = Connection::open(path).unwrap();
                    db.execute_batch("PRAGMA foreign_keys=ON").unwrap();
                    // Take the write lock before the capacity read, as the
                    // single owner does for each command on the Worker.
                    db.set_transaction_behavior(rusqlite::TransactionBehavior::Immediate);
                    start.wait();
                    reply(
                        Op::Enroll,
                        transaction(&mut db, |tx| {
                            let scope = Scope {
                                school,
                                policy,
                                principal: &user("owner"),
                                selection: Selection {
                                    kind: Some(Kind::Staff),
                                    actor_id: Some(ActorId::new("staff-id")?),
                                    year: None,
                                },
                                now: clock(),
                            };
                            apply(&Store::open(tx, school)?, scope, Op::Enroll, body)
                        }),
                    )
                })
            });
            handles.map(|handle| handle.join().unwrap())
        })
    }

    fn upload(&mut self, grant: &Value, bytes: &[u8]) {
        self.bucket
            .put(grant["storageKey"].as_str().unwrap(), bytes);
    }
    fn advance_identity(&mut self, ms: i64) {
        self.offset += ms;
    }
    fn account(&mut self, input: &edaya_identity::services::Call) -> super::AccountAnswer {
        use edaya_identity::services::{Service, transaction_outcome};
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as i64
            + self.offset;
        transaction(&mut self.accounts, |tx| {
            let store = edaya_sqlite::identity::IdentityStore(tx);
            let service = Service {
                config: &self.config,
                store: &store,
                now,
            };
            transaction_outcome(service.run(input), false).map_err(|_| Error::Storage)
        })
        .expect("native account transaction")
        .map_err(|e| e.1.to_owned())
    }
    fn lose_setup_reply(&mut self) {
        self.creation
            .get_or_insert_with(|| Host::new().unwrap())
            .stop = Stop::LostReply;
    }
    fn fail_second_document(&mut self, enabled: bool) {
        let sql = if enabled {
            include_str!("../../fixtures/reject-second-document.sql")
        } else {
            "DROP TRIGGER reject_second_document"
        };
        self.school.execute_batch(sql).unwrap();
    }
    fn restart(&mut self) {
        self.accounts = Connection::open(self.files.path().join("account.db")).unwrap();
        self.school = Connection::open(self.files.path().join("school.db")).unwrap();
        self.school.execute_batch("PRAGMA foreign_keys=ON").unwrap();
    }
    fn call(&mut self, role: Role, op: Op, body: Value) -> Reply {
        reply(op, self.execute(role, op, body))
    }
}

fn reply(op: Op, result: Result<Value>) -> Reply {
    result.map_err(|error| match error {
        Error::Conflict(code, _) => Failure::Conflict(code.into()),
        Error::Forbidden => Failure::Forbidden,
        Error::Suspended => Failure::Suspended,
        Error::Invalid(_) => Failure::Invalid,
        Error::Storage => Failure::Unavailable,
        _ => panic!("{op:?} unexpected native failure: {error:?}"),
    })
}

fn run(repo: &Store<Native<'_>>, s: &Session, op: Op, input: Value) -> Result<Value> {
    use Op::*;
    let actor = &s.actor;
    let now = clock();
    Ok(match op {
        InstallStructure => {
            let levels =
                from_value(json!({"templates":input["templates"],"levels":input["levels"]}))
                    .unwrap();
            let dataset = onboarding::catalog::resolve(None, None, &levels)?;
            json!(edaya_school::services::onboarding::apply_structure(
                repo,
                actor,
                &dataset,
                &levels,
                from_value(input["academicYearId"].clone()).unwrap(),
                now
            )?)
        }
        SelectCourse => json!(enrollment::participation::manage(
            repo,
            actor,
            from_value(input).unwrap(),
            now
        )?),
        CreateQuiz => json!(assessments::create(
            repo,
            actor,
            from_value(input).unwrap(),
            now
        )?),
        EditQuiz => json!(assessments::update(
            repo,
            actor,
            from_value(input).unwrap(),
            now
        )?),
        WriteMarks => json!(assessments::record(
            repo,
            actor,
            from_value(input).unwrap(),
            now
        )?),
        WriteMark | Compliance => json!(assessments::single(
            repo,
            actor,
            from_value(input).unwrap(),
            op == Compliance,
            now
        )?),
        SubmitMarks => json!(assessments::submit(
            repo,
            actor,
            from_value(input).unwrap(),
            now
        )?),
        ClassSchedule | TeacherSchedule | TeacherHistory | StudentHistory => {
            let days = from_value(input.clone()).unwrap();
            let teacher = || from_value(input["teacherId"].clone()).unwrap();
            let class = || from_value(input["classGroupId"].clone()).unwrap();
            let year = || from_value(input["academicYearId"].clone()).unwrap();
            match op {
                TeacherHistory => json!(calendar::teacher_history(
                    repo,
                    s,
                    calendar::TeacherHistory {
                        teacher: teacher(),
                        year: year(),
                        days,
                        class: from_value(input["classGroupId"].clone()).unwrap(),
                        subject: from_value(input["classSubjectId"].clone()).unwrap()
                    },
                    now
                )?),
                StudentHistory => json!(calendar::student_history(
                    repo,
                    actor,
                    from_value(input["studentId"].clone()).unwrap(),
                    &year(),
                    days,
                    now
                )?),
                ClassSchedule => {
                    json!({"events":calendar::timetable(repo,s,calendar::For::Class(&class()),days,now)?})
                }
                _ => {
                    json!({"events":calendar::timetable(repo,s,calendar::For::Teacher(&teacher()),days,now)?})
                }
            }
        }
        Reschedule | CancelLesson | EditLesson => {
            use edaya_school::domain::timetable::calendar::Change;
            let cmd = match op {
                Reschedule => Change::Reschedule(from_value(input).unwrap()),
                EditLesson => Change::Edit(from_value(input).unwrap()),
                _ => Change::Cancel(from_value(input["lessonSessionId"].clone()).unwrap()),
            };
            json!(calendar::revise(repo, actor, cmd, now)?)
        }
        CreateSignature | CreateAsset => {
            use edaya_school::domain::documents::files::Category;
            let kind = if op == CreateSignature {
                Category::Signature
            } else {
                Category::Asset
            };
            let a = documents::files::create(
                repo,
                s,
                from_value(input).unwrap(),
                kind,
                1_048_576,
                now,
            )?
            .attachment;
            json!({"attachmentId":a.id,"storageKey":a.storage_key})
        }
        ClearAsset => json!(documents::files::clear_asset(
            repo,
            s,
            input["purpose"].as_str().unwrap(),
            now
        )?),
        ClearSignature => json!(documents::files::clear_signature(
            repo,
            s,
            from_value(input).unwrap(),
            now
        )?),
        FinishSignature | FinishAsset => unreachable!(),
        Enroll => json!(enrollment::change(
            repo,
            actor,
            Change::Enroll(from_value(input).unwrap()),
            now
        )?),
        Promote => json!(enrollment::change(
            repo,
            actor,
            Change::Promote(from_value(input).unwrap()),
            now
        )?),
        Roster => {
            let (_, students) = enrollment::placement::roster(
                repo,
                actor,
                &from_value(input["classGroupId"].clone()).unwrap(),
                None,
            )?;
            json!({"students":students})
        }
        Draft | Submit => json!(attendance::change(
            repo,
            actor,
            if op == Draft {
                Mark::DraftSaved
            } else {
                Mark::Submitted
            },
            from_value(input).unwrap(),
            now
        )?),
        Sheet => {
            let call =
                attendance::detail(repo, actor, &from_value(input["sheetId"].clone()).unwrap())?;
            let marks = call
                .marks()
                .into_iter()
                .map(|(_, entry)| entry)
                .collect::<Vec<_>>();
            json!({"students":call.students,"marks":marks})
        }
        SetTeacher => json!(teaching::status(
            repo,
            actor,
            &from_value(input["teacherId"].clone()).unwrap(),
            input["isActive"].as_bool().unwrap()
        )?),
        RemoveAssignment => {
            teaching::remove_assignment(
                repo,
                actor,
                input["teacherAssignmentId"].as_str().unwrap(),
            )?;
            Value::Null
        }
        Configure => json!(edaya_school::services::people::intake::update(
            repo,
            actor,
            from_value(input).unwrap()
        )?),
        CreateFee => json!(finance::edit(
            repo,
            actor,
            edaya_school::domain::finance::Action::Create,
            from_value(input).unwrap(),
            now
        )?),
        Subscribe => json!(finance::enroll(
            repo,
            actor,
            from_value(input).unwrap(),
            now
        )?),
        Charge => json!(finance::materialize(
            repo,
            actor,
            input["enrollmentId"].as_str().unwrap(),
            now
        )?),
        Withdraw => json!(finance::withdraw(
            repo,
            actor,
            from_value(input).unwrap(),
            now
        )?),
        Adjust | Waive | VoidCharge => {
            use edaya_school::domain::finance::Change;
            let change = match op {
                Adjust => Change::Adjust,
                Waive => Change::Waive,
                _ => Change::Cancel,
            };
            json!(finance::reduce(
                repo,
                actor,
                change,
                from_value(input).unwrap(),
                now
            )?)
        }
        Pay | Refund => json!(finance::record(
            repo,
            actor,
            op == Refund,
            from_value(input).unwrap(),
            now
        )?),
        Balance => views::account(
            repo,
            actor,
            views::AccountView::Summary(from_value(input).unwrap()),
            now,
        )?,
        Start | ReplyTo | Thread => {
            let service = Conversations::open(repo, actor, now)?;
            match op {
                Start => json!(service.execute(Command::Start(from_value(input).unwrap()))?),
                ReplyTo => json!(service.execute(Command::Reply(from_value(input).unwrap()))?),
                _ => json!(service.get(from_value(input).unwrap())?),
            }
        }
        SaveResources => {
            let rows: Vec<Value> = from_value(input["entities"].clone()).unwrap();
            let ids = entities::save_all(rows, |mut row| {
                entities::named(&mut row, false, now)?;
                Ok(scheduling::resource(repo, actor, from_value(row).unwrap())?.id)
            })?;
            json!({"ids":ids})
        }
        Resources => json!(scheduling::resources(repo, actor)?),
        Reserve => json!(scheduling::allocate(
            repo,
            actor,
            from_value(input).unwrap()
        )?),
        Issue => json!(documents::issue(
            repo,
            s,
            from_value(input).unwrap(),
            false,
            now
        )?),
        Document => json!(documents::get(repo, s, input["id"].as_str().unwrap())?),
        Batch => {
            let rows = documents::issue_batch(repo, s, from_value(input).unwrap(), now)?;
            let items = rows
                .into_iter()
                .map(|row| {
                    let mut item = json!({"requestId":row.request_id,"sourceId":row.source_id});
                    match row.outcome {
                        Ok(id) => {
                            item["status"] = json!("requested");
                            item["issuanceId"] = json!(id);
                        }
                        Err(code) => {
                            item["status"] = json!("denied");
                            item["failureCode"] = json!(code);
                        }
                    }
                    item
                })
                .collect::<Vec<_>>();
            json!({"items":items})
        }
        Provision | SetActive | InviteSchool | ChangeInvite | Invites | MailClaim
        | MailComplete | Review | Admit => unreachable!(),
    })
}
