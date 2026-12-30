use edaya_foundation::Database;
use edaya_foundation::transaction;
use edaya_identity::{
    domain::{Result, STORAGE},
    services::{Call, Config, Output, Service, transaction_outcome},
};
use edaya_sqlite::identity::{IdentityStore, SCHEMA};
use serde_json::{Value, json};

#[edaya_foundation::scenario]
fn denials_commit_but_storage_errors_rollback() {
    let mut db = Database::open_in_memory().unwrap();
    db.execute_batch(SCHEMA).unwrap();
    let config = config();
    let mut run = |action: &str, body: Value, abort: bool| -> Result<Output> {
        transaction(&mut db, |tx| {
            let service = Service {
                config: &config,
                store: &IdentityStore(tx),
                now: 1000,
            };
            let outcome = service.run(&Call {
                action: action.to_owned(),
                body,
                ip: "local".into(),
                ..Default::default()
            });
            transaction_outcome(if abort { Err(STORAGE) } else { outcome })
                .map_err(|_| edaya_school::domain::Error::Storage)
        })
        .map_err(|_| STORAGE)?
    };
    let first = run(
        "otp/start",
        json!({"kind":"email","value":"owner@example.test","requestId":"test"}),
        false,
    )
    .unwrap();
    let wrong = json!({"challenge":first.body["challenge"],"code":"wrong"});
    assert_eq!(run("otp/verify", wrong.clone(), true).err(), Some(STORAGE));
    for _ in 0..4 {
        assert_eq!(
            run("otp/verify", wrong.clone(), false).err().unwrap().1,
            "invalid_code"
        );
    }
    assert_eq!(
        run("otp/verify", wrong, false).err().unwrap().1,
        "attempts_exhausted"
    );
}

fn with_identity(
    db: &Database,
    cfg: &Config,
    now: i64,
    run: impl FnOnce(&Service<'_, IdentityStore<edaya_foundation::FixtureSql<'_>>>) -> Result<Output>,
) -> Result<Output> {
    edaya_foundation::atomic(db, |tx| {
        let service = Service {
            config: cfg,
            store: &IdentityStore(edaya_foundation::FixtureSql(tx)),
            now,
        };
        transaction_outcome(run(&service)).map_err(|_| edaya_school::domain::Error::Storage)
    })
    .map_err(|_| STORAGE)?
}

fn deferred_start(n: i64) -> Call {
    Call {
        action: "otp/start".into(),
        body: json!({"kind":"email","value":"recipient@example.test","requestId":n.to_string()}),
        ip: "local".into(),
        defer_otp: true,
        ..Default::default()
    }
}

#[edaya_foundation::scenario]
fn deferred_otp_replays_do_not_consume_or_bypass_the_destination_quota() -> Result<()> {
    let db = Database::open_in_memory().unwrap();
    db.execute_batch(SCHEMA).unwrap();
    let cfg = config();
    let start = |n| {
        with_identity(&db, &cfg, n * 61_000, |service| {
            service.run(&deferred_start(n))
        })
    };
    // Use normal limits here. The disposable Worker allows higher fixture volume.
    for n in 1..=5 {
        let first = start(n)?;
        assert!(first.delivery.is_none());
        let again = start(n)?;
        assert_eq!(again.body["challenge"], first.body["challenge"]);
        assert!(again.delivery.is_none());
    }
    assert_eq!(start(6).err().unwrap().1, "rate_limited");
    Ok(())
}

#[edaya_foundation::scenario]
fn only_a_live_unclaimed_otp_can_issue_a_code_for_its_decision() -> Result<()> {
    use edaya_identity::ports::Store;
    let db = Database::open_in_memory().unwrap();
    db.execute_batch(SCHEMA).unwrap();
    let cfg = config();
    let prepare = |n| {
        with_identity(&db, &cfg, n * 61_000, |service| {
            let out = service.run(&deferred_start(n))?;
            let id = out.body["challenge"].as_str().unwrap();
            let mut row = service.store.get("otp", id)?.unwrap();
            assert!(row["digest"].is_null());
            // The partition coordinator adds the durable decision reference on commit.
            row["dispatch"] = json!({"transaction":"original"});
            service.store.put("otp", id, &row, service.now + 900_000)?;
            Ok(out)
        })
    };
    let first = prepare(1)?;
    let id = first.body["challenge"].as_str().unwrap();
    let verify = |body| {
        with_identity(&db, &cfg, 62_000, |service| {
            service.run(&Call {
                action: "otp/verify".into(),
                body,
                ..Default::default()
            })
        })
    };
    assert_eq!(
        verify(json!({"challenge":id})).err().unwrap().1,
        "invalid_request"
    );
    assert_eq!(
        verify(json!({"challenge":id,"code":"123456"}))
            .err()
            .unwrap()
            .1,
        "invalid_code"
    );
    let claim = |id: &str, tx: &str, now| {
        with_identity(&db, &cfg, now, |service| service.claim_otp(id, tx))
    };
    assert!(claim(id, "other", 62_000)?.delivery.is_none());
    let issued = claim(id, "original", 62_000)?;
    assert!(issued.delivery.is_some());
    assert_eq!(issued.body["delivery"], "uncertain");
    assert!(claim(id, "original", 62_000)?.delivery.is_none());
    let second = prepare(2)?;
    let expired = claim(
        second.body["challenge"].as_str().unwrap(),
        "original",
        second.body["expiresAt"].as_i64().unwrap(),
    )?;
    assert!(expired.delivery.is_none());
    assert_eq!(expired.body["lifecycle"], "expired");
    Ok(())
}

#[path = "common/account.rs"]
mod account;
use account::config;
use edaya_application::identity::{self, AccountAccess};
use std::cell::RefCell;

struct Account {
    live: RefCell<Option<Value>>,
    db: RefCell<Database>,
    config: Config,
    code: RefCell<Option<Value>>,
}

impl AccountAccess for Account {
    async fn call(&self, call: &Call) -> Result<Output> {
        if call.action == "authenticate" {
            return self
                .live
                .borrow()
                .clone()
                .map(|body| Output {
                    body,
                    ..Default::default()
                })
                .ok_or(edaya_identity::domain::REAUTH);
        }
        transaction(&mut self.db.borrow_mut(), |tx| {
            let service = Service {
                config: &self.config,
                store: &IdentityStore(tx),
                now: 1000,
            };
            transaction_outcome(service.run(call)).map_err(|_| edaya_school::domain::Error::Storage)
        })
        .map_err(|_| STORAGE)?
    }
    async fn deliver(&self, delivery: &Value) -> Result<&'static str> {
        // A provider must be able to observe the committed challenge.
        use edaya_identity::ports::Store;
        let db = self.db.borrow();
        assert!(db.is_autocommit());
        let store = IdentityStore(edaya_foundation::FixtureSql(&db));
        let key = delivery["challenge"].as_str().unwrap();
        assert_eq!(store.get("otp", key)?.unwrap()["delivery"], "pending");
        self.code.replace(Some(delivery["code"].clone()));
        Ok("sent")
    }
    async fn project(&self, _: &Value) -> Result<()> {
        unreachable!()
    }
}

#[edaya_foundation::scenario]
fn challenge_commits_before_delivery_and_receipt_is_persisted() -> Result<()> {
    let db = Database::open_in_memory().unwrap();
    db.execute_batch(SCHEMA).unwrap();
    let account = Account {
        live: Default::default(),
        config: config(),
        db: RefCell::new(db),
        code: Default::default(),
    };
    let execute = |action: &str, body: Value| {
        futures_executor::block_on(identity::execute(
            &account,
            &Call {
                action: action.into(),
                body,
                ip: "local".into(),
                ..Default::default()
            },
        ))
    };
    let first = execute(
        "otp/start",
        json!({"kind":"email","value":"creator@example.test","requestId":"first"}),
    )?;
    assert!(first.delivery.is_none());
    let id = &first.body["challenge"];
    let status = execute("otp/status", json!({"challenge":id}))?;
    assert_eq!(status.body["delivery"], "sent");
    let verified = execute(
        "otp/verify",
        json!({"challenge":id,"code":account.code.take().unwrap()}),
    )?;
    assert_eq!(verified.body["state"], "registration_required");
    let registered = execute(
        "registration/complete",
        json!({"challenge":id,"proof":verified.body["proof"]}),
    )?;
    assert_eq!(registered.body["state"], "complete");
    let access = futures_executor::block_on(account.call(&Call {
        action: "access-token".into(),
        credential: registered.credential.unwrap(),
        body: json!({"resource":account.config.origin}),
        ..Default::default()
    }))?;
    let keys = transaction(&mut account.db.borrow_mut(), |tx| {
        Service {
            config: &account.config,
            store: &IdentityStore(tx),
            now: 1000,
        }
        .jwks()
        .map_err(|_| edaya_school::domain::Error::Storage)
    })
    .unwrap();
    let keys: edaya_crypto::bearer::Jwks = serde_json::from_value(keys).unwrap();
    let auth = format!("Bearer {}", access.body["accessToken"].as_str().unwrap());
    let p = keys
        .verify(&auth, &account.config.origin, &account.config.origin, 1)
        .unwrap();
    assert_eq!(
        p.subject.as_str(),
        registered.body["user"]["id"].as_str().unwrap()
    );
    Ok(())
}

#[edaya_foundation::scenario]
fn renewing_a_revoked_teacher_scope_requires_a_new_login() {
    let reads = std::cell::Cell::new(0);
    let scope = json!({"schoolId":"eden","teacherId":"t1"});
    let answer = futures_executor::block_on(edaya_application::identity::renewal(
        &Call::default(),
        false,
        async || {
            reads.set(reads.get() + 1);
            let scope = if reads.get() == 1 {
                scope.clone()
            } else {
                Value::Null
            };
            Ok::<_, edaya_identity::domain::Fault>(
                json!({"session":{"teacherScope":scope},"totp":false}),
            )
        },
        async |current| {
            assert_eq!(current, &scope);
            Ok(())
        },
    ));
    assert_eq!(answer.err(), Some(edaya_identity::domain::REAUTH));
    assert_eq!(reads.get(), 2);
}
use edaya_application::identity::{AccessPolicy, InvitationAccess};
use edaya_identity::domain::REAUTH;
use edaya_school::domain::{Assurance, Error, Principal, SubjectId};
use futures_executor::block_on;
use std::cell::Cell;

struct Policy {
    service: Account,
    enabled: Cell<bool>,
    row: RefCell<Value>,
    accepted: RefCell<Option<Value>>,
    bootstrapped: Cell<bool>,
}
impl Policy {
    fn new() -> Self {
        let db = Database::open_in_memory().unwrap();
        db.execute_batch(SCHEMA).unwrap();
        let mut cfg = config();
        cfg.privileged_totp = true;
        Self {
            service: Account {
                config: cfg,
                db: RefCell::new(db),
                code: Default::default(),
                live: Default::default(),
            },
            enabled: Cell::new(true),
            row: RefCell::new(
                json!({"id":"offer","kind":"school-creation","value":"head@example.test","channel":"email","privileged":true,"version":2,"schoolName":"Eden","expiresAt":100000}),
            ),
            accepted: Default::default(),
            bootstrapped: Default::default(),
        }
    }
}
impl AccountAccess for Policy {
    async fn call(&self, c: &Call) -> Result<Output> {
        self.service.call(c).await
    }
    async fn deliver(&self, item: &Value) -> Result<&'static str> {
        self.service.deliver(item).await
    }
    async fn project(&self, _: &Value) -> Result<()> {
        Err(STORAGE)
    }
}
impl AccessPolicy for Policy {
    fn require_strong(&self) -> bool {
        true
    }
    async fn teacher(&self, scope: &Value, _: &Value) -> Result<()> {
        if !scope.is_null() && !self.enabled.get() {
            Err(REAUTH)
        } else {
            Ok(())
        }
    }
    async fn bootstrap(&self, _: &Principal, email: &Value) -> Result<()> {
        assert_eq!(email, "head@example.test");
        self.bootstrapped.set(true);
        Ok(())
    }
    async fn privileged(&self, _: &Principal) -> Result<bool> {
        Ok(true)
    }
    async fn terms(&self, input: &Value) -> Result<Value> {
        identity::accepted(
            &input["terms"],
            &json!({"enforced":true,"document":{"locale":"fr","version":"v2","documentHash":"published"}}),
        )
    }
}
impl InvitationAccess for Policy {
    fn digest(&self, token: &str) -> Result<String> {
        Ok(edaya_identity::services::crypto::sha(token))
    }
    async fn review(&self, digest: String) -> Result<Value> {
        if digest != self.digest("test-creation-offer")? {
            return Err(identity::BAD_CLAIM);
        }
        Ok(self.row.borrow().clone())
    }
    async fn contact(&self, id: &Value) -> Result<Value> {
        assert_eq!(id, "offer");
        Ok(self.row.borrow().clone())
    }
    async fn accept(
        &self,
        id: &Value,
        request: &Value,
        subject: &Value,
        version: &Value,
    ) -> Result<()> {
        assert_eq!(id, "offer");
        assert_eq!(request, "accept");
        assert_eq!(version, 2);
        self.accepted.replace(Some(subject.clone()));
        Ok(())
    }
}
fn terms() -> Value {
    json!({"accepted":true,"locale":"fr","version":"v2"})
}
#[edaya_foundation::scenario]
fn privileged_claim_is_bound_to_terms_contact_and_second_factor() -> Result<()> {
    let host = Policy::new();
    let claim = |body, review| {
        block_on(identity::claims(
            &host,
            Call {
                body,
                ..Default::default()
            },
            review,
        ))
    };
    assert_eq!(
        claim(json!({"token":"short"}), true).err(),
        Some(identity::BAD_CLAIM)
    );
    let ticket = claim(json!({"token":"test-creation-offer"}), true)?.body;
    let mut body = json!({"claim":ticket["claim"],"requestId":"accept","terms":{"accepted":true,"locale":"fr","version":"old"}});
    assert_eq!(
        claim(body.clone(), false).err().unwrap().1,
        "terms_acceptance_required"
    );
    body["terms"] = terms();
    let first = claim(body.clone(), false)?;
    assert_eq!(first.body["state"], "enrollment_required");
    assert!(first.credential.is_none() && host.accepted.borrow().is_none());
    body["authenticatorCode"] = json!(account::authenticator(&first.body, 1000));
    let accepted = claim(body.clone(), false)?;
    assert_eq!(accepted.body["state"], "accepted");
    assert_eq!(accepted.body["recoveryCodes"].as_array().unwrap().len(), 10);
    let credential = accepted.credential.unwrap();
    let session = block_on(identity::authenticate(
        &host,
        "session",
        Call {
            credential: credential.clone(),
            ..Default::default()
        },
    ))?;
    let id = session.body["user"]["id"].as_str().unwrap();
    assert_eq!(host.accepted.borrow().as_ref().unwrap(), id);
    let store = host.service.db.borrow();
    let repo = IdentityStore(edaya_foundation::FixtureSql(&store));
    let digest = edaya_identity::services::crypto::sha(&credential);
    let rows = identity::session_rows(&repo, id, &digest).unwrap();
    assert_eq!(
        identity::session_rows(&repo, "other", &digest).unwrap_err(),
        Error::Forbidden
    );
    assert!(
        identity::session_rows(&repo, id, "missing")
            .unwrap()
            .is_null()
    );
    let (_, renew) = block_on(identity::renewal(
        &Call {
            credential,
            ..Default::default()
        },
        false,
        async || Ok::<_, edaya_identity::domain::Fault>(rows.clone()),
        async |_| panic!("unscoped login"),
    ))?;
    assert!(renew.requires_totp);
    drop(store);
    host.row.replace(Value::Null);
    assert_eq!(claim(body, false).err(), Some(identity::BAD_CLAIM));
    Ok(())
}

#[edaya_foundation::scenario]
fn privilege_change_requires_reauthentication_before_new_tokens() {
    let host = Policy::new();
    let auth = |action: &str, body: Value, credential: &str| {
        block_on(identity::authenticate(
            &host,
            action,
            Call {
                body,
                credential: credential.into(),
                ..Default::default()
            },
        ))
    };
    let start = auth(
        "otp/start",
        json!({"kind":"email","value":"new@example.test","terms":terms()}),
        "",
    )
    .unwrap();
    let challenge = &start.body["challenge"];
    let verify = auth(
        "otp/verify",
        json!({"challenge":challenge,"code":host.service.code.take().unwrap()}),
        "",
    )
    .unwrap();
    let out = auth(
        "registration/complete",
        json!({"challenge":challenge,"proof":verify.body["proof"],"terms":terms()}),
        "",
    )
    .unwrap();
    let session = out.credential.unwrap();
    assert_eq!(
        auth("security", json!({}), &session).unwrap().body["totpRequired"],
        true
    );
    assert_eq!(
        auth(
            "access-token",
            json!({"resource":host.service.config.origin}),
            &session
        )
        .err(),
        Some(REAUTH)
    );
    assert_eq!(
        auth(
            "notification-language/select",
            json!({"locale":"fr"}),
            &session
        )
        .err(),
        Some(REAUTH)
    );
}
#[edaya_foundation::scenario]
fn a_verified_token_alone_cannot_bootstrap_an_operator_or_override_a_revoked_teacher() {
    let h = Policy::new();
    let mut p = Principal {
        subject: SubjectId::new("user").unwrap(),
        assurance: Assurance::Verified,
        teacher_scope: None,
    };
    let lookup = || block_on(identity::principal(&h, "fixture".into(), false));
    assert!(matches!(lookup(), Err(Error::Unauthorized)));
    let set = |p: &Principal| {
        h.service
            .live
            .replace(Some(json!({"principal":p,"email":"head@example.test"})));
    };
    set(&p);
    lookup().unwrap();
    assert!(!h.bootstrapped.get());
    p.assurance = Assurance::Strong;
    set(&p);
    lookup().unwrap();
    assert!(h.bootstrapped.get());
    p.teacher_scope =
        Some(serde_json::from_value(json!({"schoolId":"eden","teacherId":"t"})).unwrap());
    set(&p);
    lookup().unwrap();
    h.enabled.set(false);
    assert!(matches!(lookup(), Err(Error::Unauthorized)));
    assert_eq!(
        identity::verified_session(&p, &json!({"scope":null})).err(),
        Some(REAUTH)
    );
    assert!(identity::verified_session(&p, &json!({"scope":p.teacher_scope})).is_ok());
}
#[edaya_foundation::scenario]
fn advertised_login_options_follow_teacher_and_phone_provider_availability() {
    for available in [false, true] {
        let out = block_on(identity::methods(
            identity::SignInMethods {
                whatsapp: available,
                sms: true,
                registration: false,
            },
            async || Ok(available),
        ))
        .unwrap()
        .body;
        assert_eq!(out["teacherCodesAvailable"], available);
        let phone = &out["methods"][1];
        assert_eq!(phone["available"], available);
        if available {
            assert_eq!(phone["channels"], json!(["whatsapp", "sms"]));
            assert!(
                !phone["methodPrefixes"]["sms"]
                    .as_array()
                    .unwrap()
                    .is_empty()
            );
        } else {
            assert!(phone["channels"].as_array().unwrap().is_empty());
        }
    }
}

#[path = "identity/social.rs"]
mod social;
