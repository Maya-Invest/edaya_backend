use edaya_application::{
    access::{self, Support},
    invitations::{self, Ownership},
    messaging::{self, Messaging, Status},
};
use edaya_foundation::Database;
use edaya_foundation::transaction;
use edaya_platform::domain::{
    onboarding::claims::{Acceptance, Decision, Transfer},
    support::{Action as Visit, Permit, View},
};
use edaya_school::domain::{
    ActorId, Error, Instant, Kind, Result, SchoolId, SubjectId, communications::Methods,
    notifications::messaging::*,
};
use edaya_sqlite::platform::{PlatformStore, SCHEMA};
use futures_executor::block_on;
use std::cell::{Cell, RefCell};

fn now() -> Instant {
    "2026-09-01T08:30:00Z".parse().unwrap()
}
fn subject() -> SubjectId {
    SubjectId::new("guardian").unwrap()
}
fn school() -> SchoolId {
    SchoolId::new("eden").unwrap()
}

struct Contacts {
    kind: Kind,
    db: RefCell<Database>,
    proof: RefCell<Option<String>>,
    allow_delivery: Cell<bool>,
}
impl Messaging for Contacts {
    type Error = Error;
    async fn scope(&self) -> Result<(Account, Methods, Settings)> {
        Ok((
            Account {
                subject_id: subject(),
                school_id: school(),
                kind: self.kind,
                profile_id: ActorId::new("guardian-id")?,
            },
            Methods {
                allowed: vec![edaya_school::domain::communications::Method::Sms],
                default: None,
            },
            Settings::initial(self.kind),
        ))
    }
    async fn reserve(&self, _: &Account, q: &Start) -> Result<bool> {
        match q.kind {
            Medium::Email => assert_eq!(q.value, "family@example.test"),
            Medium::Phone => assert_eq!(q.value, "+12345678901"),
        }
        Ok(self.allow_delivery.get())
    }
    async fn primary(&self, _: &Account) -> Result<Primary> {
        Ok(Primary::default())
    }
    async fn apply(&self, operation: Operation) -> Result<Outcome> {
        transaction(&mut self.db.borrow_mut(), |tx| {
            edaya_school::services::notifications::messaging::run(
                PlatformStore::new(tx).messaging(),
                &subject(),
                operation,
                now(),
            )
        })
    }
    async fn deliver(&self, challenge: &Challenge) -> Result<()> {
        assert!(self.db.borrow().is_autocommit());
        self.proof.replace(Some(challenge.code.clone()));
        Ok(())
    }
}

#[edaya_foundation::scenario]
fn verify_custom_contact_under_the_current_profile() -> Result<()> {
    let db = Database::open_in_memory().unwrap();
    db.execute_batch(SCHEMA).unwrap();
    let host = Contacts {
        kind: Kind::Guardian,
        db: RefCell::new(db),
        proof: Default::default(),
        allow_delivery: Cell::new(true),
    };
    let start = || {
        Action::Start(Start {
            kind: Medium::Email,
            value: " family@example.test ".into(),
            locale: Default::default(),
        })
    };
    let other = SchoolId::new("another")?;
    assert_eq!(
        block_on(messaging::execute(&host, &subject(), &other, start())).err(),
        Some(Error::Forbidden)
    );
    assert!(host.proof.borrow().is_none());
    let run = |action| block_on(messaging::execute(&host, &subject(), &school(), action));
    let Status::Pending(challenge) = run(start())? else {
        panic!("challenge expected")
    };
    let code = host.proof.take().unwrap();
    let Status::Preferences(settings) = run(Action::Confirm(Confirm { challenge, code }))? else {
        panic!("verified preferences expected")
    };
    assert_eq!(
        settings.settings.custom_email.as_deref(),
        Some("family@example.test")
    );
    Ok(())
}

struct VisitHost(Cell<bool>);
impl Support for &VisitHost {
    type Error = Error;
    type Output = View;
    async fn permit(&self) -> Result<Permit> {
        Ok(Permit {
            school: school(),
            owner: subject(),
            action: Visit::Structure,
        })
    }
    async fn read(&self, _: Permit) -> Result<View> {
        self.0.set(false);
        Ok(View::Structure(
            serde_json::from_value(
                serde_json::json!({"academicYears":1,"gradeLevels":1,"classGroups":1}),
            )
            .unwrap(),
        ))
    }
    async fn finish(self, view: View) -> Result<View> {
        if !self.0.get() {
            return Err(Error::Forbidden);
        }
        Ok(view)
    }
}
#[edaya_foundation::scenario]
fn support_read_is_withheld_when_permission_expires_before_audit() {
    let host = VisitHost(Cell::new(true));
    assert_eq!(
        block_on(access::inspect(&host)).err(),
        Some(Error::Forbidden)
    );
}

struct Owner(Cell<bool>);
impl Ownership for Owner {
    type Error = Error;
    async fn apply(&self, _: &Transfer) -> Result<Decision> {
        Ok(Decision::Inactive)
    }
    async fn finalize(&self, _: Transfer, decision: Decision) -> Result<Decision> {
        self.0.set(true);
        Ok(decision)
    }
}
#[edaya_foundation::scenario]
fn transfer_finalizes_a_denied_membership_before_returning_the_conflict() -> Result<()> {
    let host = Owner(Cell::new(false));
    let plan = Transfer {
        command: Acceptance {
            id: "invite".into(),
            subject_id: subject(),
            request_id: "one".into(),
            version: 1,
        },
        school: school(),
        outgoing: SubjectId::new("original")?,
        email: "family@example.test".into(),
        retain: false,
        started: now(),
    };
    assert!(matches!(
        block_on(invitations::ownership(&host, async || Ok(Some(plan)))),
        Err(Error::Conflict("TRANSFER_MEMBERSHIP_INACTIVE", _))
    ));
    assert!(host.0.get());
    Ok(())
}

#[edaya_foundation::scenario]
fn wrong_manager_never_reaches_platform_and_failed_scope_never_previews() -> Result<()> {
    use edaya_application::delivery::{Inspection, inspect};
    use edaya_platform::domain::support::Manager;
    use edaya_school::domain::{Assurance, Principal};
    let caller = Principal {
        subject: subject(),
        assurance: Assurance::Verified,
        teacher_scope: None,
    };
    let result: Result<()> = block_on(access::manage(
        &school(),
        &caller,
        async || {
            Ok(Manager {
                school_id: school(),
                subject: SubjectId::new("other")?,
                staff_id: ActorId::new("staff")?,
                configure: true,
            })
        },
        async |_| panic!("stale manager reached Platform"),
    ));
    assert_eq!(result, Err(Error::Forbidden));
    let preview = block_on(inspect(
        Inspection::Preview,
        async || Err(Error::Forbidden),
        |_| panic!("preview provider called"),
    ));
    assert_eq!(preview, Err(Error::Forbidden));
    Ok(())
}

#[edaya_foundation::scenario]
fn privileged_access_blocks_the_operation_and_short_circuits_strong_sessions() -> Result<()> {
    use edaya_school::domain::{Assurance, Principal};
    let principal = Principal {
        subject: subject(),
        assurance: Assurance::Verified,
        teacher_scope: None,
    };
    let entered = Cell::new(false);
    let drive = async || {
        entered.set(true);
        Ok::<_, Error>(())
    };
    let admission = block_on(access::drive(true, &principal, async || Ok(true), drive))?;
    assert!(matches!(admission, access::Admission::Reauthenticate));
    assert!(!entered.get());
    assert_eq!(
        block_on(access::drive(
            true,
            &principal,
            async || Err(Error::Storage),
            drive
        ))
        .err(),
        Some(Error::Storage)
    );
    assert!(!entered.get());
    let strong = Principal {
        assurance: Assurance::Strong,
        ..principal
    };
    let admission = block_on(access::drive(
        true,
        &strong,
        async || panic!("unnecessary lookup"),
        drive,
    ))?;
    assert!(matches!(admission, access::Admission::Authorized(())));
    assert!(entered.get());
    Ok(())
}

#[edaya_foundation::scenario]
fn contact_attempts_count_shared_nonces_once_across_both_owners() {
    let time = 5_000_000;
    let mut window = messaging::ContactWindow::new(time, "new".into());
    let prior = std::collections::BTreeMap::from([
        ("same".into(), time - 100_000),
        ("two".into(), time - 200_000),
        ("old".into(), time - 3_600_000),
    ]);
    let (patch, deadline) = window.stage(prior.clone());
    assert!(!patch.contains_key("old"));
    assert_eq!(deadline, time + 3_600_000);
    window.stage(prior);
    window.stage(
        [
            ("three".into(), time - 300_000),
            ("four".into(), time - 400_000),
        ]
        .into(),
    );
    assert!(window.allowed());
    window.stage([("five".into(), time - 500_000)].into());
    assert!(!window.allowed());
    let mut short = messaging::ContactWindow::new(time, "new".into());
    short.stage([("last".into(), time - 60_000)].into());
    assert!(!short.allowed());
}

#[edaya_foundation::scenario]
fn messaging_changes_require_verified_contacts_and_an_available_phone_method() -> Result<()> {
    use serde_json::json;
    let db = Database::open_in_memory().unwrap();
    db.execute_batch(SCHEMA).unwrap();
    let host = Contacts {
        kind: Kind::Guardian,
        db: RefCell::new(db),
        proof: Default::default(),
        allow_delivery: Cell::new(false),
    };
    let run = |action| block_on(messaging::execute(&host, &subject(), &school(), action));
    let update = |input| run(Action::Update(serde_json::from_value(input).unwrap()));
    assert!(matches!(
        update(json!({"phoneSource":"custom"})),
        Err(Error::Conflict("verification_required", _))
    ));
    assert!(matches!(
        update(json!({"emailSource":"use_sign_in"})),
        Err(Error::Conflict("messaging_primary_required", _))
    ));
    let start = |phone: &str| {
        run(Action::Start(Start {
            kind: Medium::Phone,
            value: phone.into(),
            locale: Default::default(),
        }))
    };
    assert!(matches!(
        start("123"),
        Err(Error::Conflict("invalid_contact", _))
    ));
    let phone = " +1 (234) 567-8901 ";
    assert!(matches!(
        start(phone),
        Err(Error::Conflict("rate_limited", _))
    ));
    assert!(host.proof.borrow().is_none());
    host.allow_delivery.set(true);
    let Status::Pending(challenge) = start(phone)? else {
        panic!("phone challenge expected")
    };
    let code = host.proof.take().unwrap();
    assert!(matches!(
        start(phone),
        Err(Error::Conflict("rate_limited", _))
    ));
    let confirm = |value: &str| {
        run(Action::Confirm(Confirm {
            challenge: challenge.clone(),
            code: value.into(),
        }))
    };
    assert!(matches!(confirm("bad"), Err(Error::Invalid(_))));
    let wrong = if code == "999999" { "999998" } else { "999999" };
    assert!(matches!(confirm(wrong)?, Status::Rejected));
    let Status::Preferences(verified) = confirm(&code)? else {
        panic!("phone verification failed")
    };
    assert_eq!(
        verified.settings.custom_phone.as_deref(),
        Some("+12345678901")
    );
    assert!(matches!(confirm(&code)?, Status::Rejected));
    update(
        json!({"phoneSource":"custom","phoneEnabled":true,"phoneMethod":"sms","pushEnabled":true}),
    )?;
    assert!(matches!(
        update(json!({"phoneMethod":"whatsapp","pushEnabled":false})),
        Err(Error::Conflict("method_unavailable", _))
    ));
    let Status::Preferences(current) = run(Action::Read)? else {
        panic!("missing settings")
    };
    assert!(current.settings.phone_enabled && current.settings.push_enabled);
    assert!(current.settings.phone_method == Method::Sms);
    assert_eq!(
        current.settings.custom_phone,
        verified.settings.custom_phone
    );
    Ok(())
}

#[edaya_foundation::scenario]
fn an_unrelated_change_keeps_push_on_for_a_teacher_until_they_turn_it_off() -> Result<()> {
    use serde_json::json;
    let db = Database::open_in_memory().unwrap();
    db.execute_batch(SCHEMA).unwrap();
    let host = Contacts {
        kind: Kind::Teacher,
        db: RefCell::new(db),
        proof: Default::default(),
        allow_delivery: Cell::new(false),
    };
    let push = |action| match block_on(messaging::execute(&host, &subject(), &school(), action))? {
        Status::Preferences(current) => Ok::<_, Error>(current.settings.push_enabled),
        _ => panic!("preferences expected"),
    };
    let update = |input| Action::Update(serde_json::from_value(input).unwrap());
    assert!(push(Action::Read)?);
    assert!(push(update(json!({"locale":"en"})))?);
    assert!(push(Action::Read)?);
    assert!(!push(update(json!({"pushEnabled":false})))?);
    assert!(!push(update(json!({"locale":"fr"})))?);
    assert!(!push(Action::Read)?);
    Ok(())
}
