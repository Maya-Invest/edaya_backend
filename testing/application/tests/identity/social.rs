use super::{Call, Config, Database, Output, Result, SCHEMA, config, json, with_identity};
use edaya_application::identity::social::{self, SchoolAcceptance, SchoolLink, Stage};
use edaya_foundation::{FixtureSql, atomic, common, observe};
use edaya_identity::domain::STORAGE;
use edaya_school::{
    domain::{
        ActorId, Assurance, Instant, Kind, Principal, SchoolId, SubjectId,
        communications::DeliveryMethods,
        onboarding::link::{Inbox, SessionInvite},
    },
    ports::onboarding::Local,
    services::{self, onboarding::link},
};
use edaya_sqlite::Store;
use futures_executor::block_on;
use serde_json::Value;

const EMAIL: &str = "guardian@example.test";

fn now() -> Instant {
    "2026-09-01T08:30:00Z".parse().unwrap()
}

fn school() -> SchoolId {
    SchoolId::new("eden").unwrap()
}

fn invitation() -> edaya_school::domain::Result<(Database, String)> {
    let db = Database::open_in_memory().unwrap();
    db.execute_batch(edaya_sqlite::SCHEMA).unwrap();
    let fixture: Vec<edaya_sqlite::InitialSchool> =
        serde_json::from_str(include_str!("../../../backend/fixtures/schools.json")).unwrap();
    fixture[0].initialize(&FixtureSql(&db))?;
    let policy = common::policy(&school())?;
    let id = atomic(&db, |tx| {
        let repo = Store::open(FixtureSql(tx), &school())?;
        let owner = services::current_session(
            &repo,
            &school(),
            &Principal {
                subject: SubjectId::new("owner")?,
                assurance: Assurance::Verified,
                teacher_scope: None,
            },
            services::Selection {
                kind: Some(Kind::Staff),
                actor_id: Some(ActorId::new("staff-id")?),
                year: None,
            },
            now(),
        )?;
        let command = json!({
            "requestId":"create", "schoolId":"eden", "firstName":"Test",
            "lastName":"Guardian", "email":EMAIL, "sendAccountInvitation":true
        });
        let guardian = services::people::register_guardian(
            &repo,
            &owner.actor,
            serde_json::from_value(command).unwrap(),
            &link::Issuer {
                vault: &edaya_crypto::invitation::Security(Some("test")),
                policy: Some(&policy),
                methods: DeliveryMethods {
                    email: true,
                    ..Default::default()
                },
                now: now(),
            },
            now(),
        )?;
        Ok(repo.latest(Kind::Guardian, &guardian.id)?.unwrap().id)
    })?;
    Ok((db, id))
}

fn inbox(id: Option<&str>) -> Inbox {
    Inbox {
        id: id.map(str::to_owned),
        addresses: vec![serde_json::from_value(json!({"kind":"email","value":EMAIL})).unwrap()],
        actor: None,
        selected: None,
        kind: None,
    }
}

struct Flow {
    school: Database,
    id: String,
    identity: Database,
    config: Config,
    transaction: Value,
    credential: String,
}

impl Flow {
    fn new() -> Result<Self> {
        let identity = Database::open_in_memory().unwrap();
        identity.execute_batch(SCHEMA).unwrap();
        let config = config();
        let run = |action: &str, body| {
            with_identity(&identity, &config, 1000, |service| {
                service.run(&Call {
                    action: action.into(),
                    body,
                    ..Default::default()
                })
            })
        };
        let start = run("social-begin", json!({"provider":"apple"}))?.body;
        let tx = &start["transaction"];
        run(
            "social-proof",
            json!({"transaction":tx,"provider":"apple","nonce":start["nonce"],"subject":"guardian"}),
        )?;
        let otp = run(
            "social/contact/start",
            json!({"transaction":tx,"kind":"email","value":EMAIL}),
        )?;
        run(
            "social/contact/verify",
            json!({"transaction":tx,"challenge":otp.body["challenge"],"code":otp.delivery.unwrap()["code"]}),
        )?;
        let login = run("social-login", json!({"transaction":tx,"eligible":true}))?;
        let (school, id) = invitation().unwrap();
        Ok(Self {
            school,
            id,
            identity,
            config,
            transaction: tx.clone(),
            credential: login.credential.unwrap(),
        })
    }

    fn command(&self, action: &str, id: Option<&str>, abort: bool) -> Result<Output> {
        with_identity(&self.identity, &self.config, 1000, |service| {
            let result = service.run(&Call {
                action: action.into(),
                body: json!({"transaction": self.transaction, "invitationId":id}),
                credential: self.credential.clone(),
                ..Default::default()
            })?;
            if abort { Err(STORAGE) } else { Ok(result) }
        })
    }

    fn context(&self) -> Result<Value> {
        Ok(self.command("social-context", None, false)?.body)
    }

    fn attempt(&self, id: &str, stop: Stop, expected: &[&str]) -> Result<SchoolAcceptance> {
        let context = self.context()?;
        let subject: SubjectId = serde_json::from_value(context["accountId"].clone()).unwrap();
        let stage: Stage = serde_json::from_value(context["state"].clone()).unwrap();
        let mut host = Host {
            flow: self,
            stop,
            trace: vec![],
        };
        let outcome = block_on(social::link_school(
            &mut host,
            subject,
            stage,
            context["selected"].as_str(),
            id,
        ));
        assert_eq!(host.trace, expected);
        observe(json!({"trace":host.trace}));
        outcome
    }
}

#[derive(PartialEq)]
enum Stop {
    Selected,
    Rejected,
    LostReply,
    Acknowledgement,
    None,
}

struct Host<'a> {
    stop: Stop,
    flow: &'a Flow,
    trace: Vec<&'static str>,
}

impl SchoolLink for Host<'_> {
    async fn eligible(&mut self) -> Result<Vec<SessionInvite>> {
        self.trace.push("eligible");
        let repo = Store::open(FixtureSql(&self.flow.school), &school()).unwrap();
        Ok(link::list(&repo, &inbox(None), now()).unwrap())
    }
    async fn select(&mut self, id: &str) -> Result<()> {
        self.flow.command("social-select-school", Some(id), false)?;
        self.trace.push("select");
        if self.stop == Stop::Selected {
            return Err(STORAGE);
        }
        Ok(())
    }
    async fn accept(&mut self, principal: Principal, id: &str) -> SchoolAcceptance {
        assert!(self.flow.identity.is_autocommit());
        assert_eq!(principal.assurance, Assurance::Verified);
        assert!(principal.teacher_scope.is_none());
        let at = if self.stop == Stop::LostReply {
            now()
        } else {
            now() + std::time::Duration::from_secs(10)
        };
        let mut data = inbox(Some(id));
        if self.stop == Stop::Rejected {
            data.kind = Some(Kind::Staff);
            data.selected = Some(school());
        }
        let decision = atomic(&self.flow.school, |tx| {
            let repo = Store::open(FixtureSql(tx), &school())?;
            let replay = repo.invite(id)?.unwrap().accepted_at.is_some();
            link::accept_guardian(&repo, &principal.subject, data, at)?;
            Ok(replay)
        });
        if matches!(
            decision,
            Err(edaya_school::domain::Error::Conflict(
                "SUBJECT_ALREADY_LINKED",
                _
            ))
        ) {
            self.trace.push("reject");
            return SchoolAcceptance::Rejected;
        }
        let replay = decision.unwrap();
        self.trace.push(if replay { "replay" } else { "accept" });
        if self.stop == Stop::LostReply {
            return SchoolAcceptance::Indeterminate(STORAGE);
        }
        SchoolAcceptance::Accepted
    }
    async fn acknowledge(&mut self, id: &str) -> Result<()> {
        self.flow.command(
            "social-school",
            Some(id),
            self.stop == Stop::Acknowledgement,
        )?;
        self.trace.push("acknowledge");
        Ok(())
    }
}

#[edaya_foundation::scenario]
fn social_ineligible_selection_never_reaches_school() -> Result<()> {
    let flow = Flow::new()?;
    assert_eq!(
        flow.attempt("absent", Stop::None, &["eligible"])?,
        SchoolAcceptance::Rejected
    );
    assert!(flow.context()?["selected"].is_null());
    Ok(())
}

#[edaya_foundation::scenario]
fn social_selection_survives_interruption_and_only_the_original_id_can_finish() -> Result<()> {
    let flow = Flow::new()?;
    let id = flow.id.as_str();
    assert_eq!(
        flow.attempt(id, Stop::Selected, &["eligible", "select"]),
        Err(STORAGE)
    );
    let pending = flow.context()?;
    assert_eq!(pending["selected"], id);
    assert_eq!(pending["state"], "school_link_required");
    assert_eq!(
        flow.attempt("other", Stop::None, &[])?,
        SchoolAcceptance::Rejected
    );
    assert_eq!(
        flow.attempt(id, Stop::None, &["accept", "acknowledge"])?,
        SchoolAcceptance::Accepted
    );
    assert_eq!(flow.context()?["state"], "identity_link_required");
    assert_eq!(
        flow.attempt(id, Stop::None, &[])?,
        SchoolAcceptance::Accepted
    );
    assert_eq!(
        flow.attempt("other", Stop::None, &[])?,
        SchoolAcceptance::Rejected
    );
    Ok(())
}

#[edaya_foundation::scenario]
fn social_lost_school_reply_and_failed_acknowledgement_preserve_one_acceptance() -> Result<()> {
    let mut flow = Flow::new()?;
    let id = flow.id.as_str();
    assert_eq!(
        flow.attempt(id, Stop::LostReply, &["eligible", "select", "accept"])?,
        SchoolAcceptance::Indeterminate(STORAGE)
    );
    let pending = flow.context()?;
    assert_eq!(pending["selected"], id);
    assert_eq!(pending["state"], "school_link_required");
    let receipt = || {
        let repo = Store::open(FixtureSql(&flow.school), &school()).unwrap();
        let row = repo.invite(id).unwrap().unwrap();
        assert_eq!(row.accepted_at, Some(now()));
        assert_eq!(json!(row.accepted_subject_id), pending["accountId"]);
    };
    receipt();
    let competitor = atomic(&flow.school, |tx| {
        let repo = Store::open(FixtureSql(tx), &school())?;
        link::accept_guardian(&repo, &SubjectId::new("other")?, inbox(Some(id)), now())
    });
    assert!(matches!(
        competitor,
        Err(edaya_school::domain::Error::Conflict(
            "INVITATION_ALREADY_ACCEPTED",
            _
        ))
    ));
    let original = std::mem::replace(&mut flow.credential, "wrong-session".into());
    assert_eq!(
        flow.attempt(id, Stop::None, &[]),
        Err(edaya_identity::domain::REAUTH)
    );
    flow.credential = original;
    assert_eq!(
        flow.attempt(id, Stop::Acknowledgement, &["replay"]),
        Err(STORAGE)
    );
    assert_eq!(flow.context()?, pending);
    receipt();
    assert_eq!(
        flow.attempt(id, Stop::None, &["replay", "acknowledge"])?,
        SchoolAcceptance::Accepted
    );
    assert_eq!(flow.context()?["state"], "identity_link_required");
    receipt();
    Ok(())
}

#[edaya_foundation::scenario]
fn social_school_refusal_keeps_the_selection_pending() -> Result<()> {
    let flow = Flow::new()?;
    assert_eq!(
        flow.attempt(&flow.id, Stop::Rejected, &["eligible", "select", "reject"])?,
        SchoolAcceptance::Rejected
    );
    let pending = flow.context()?;
    assert_eq!(pending["selected"], flow.id);
    assert_eq!(pending["state"], "school_link_required");
    Ok(())
}
