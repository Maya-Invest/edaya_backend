use edaya_foundation::Database;
use edaya_foundation::FixtureSql;
use edaya_identity::{
    domain::Fault,
    ports::Store,
    services::{Call, Config, Output, Service, crypto, snapshot},
};
use edaya_sqlite::identity::{IdentityStore, SCHEMA};
use serde_json::{Value, json};

fn setup(db: &Database) -> (Config, IdentityStore<FixtureSql<'_>>) {
    db.execute_batch(SCHEMA).unwrap();
    let config = Config {
        crypto: &edaya_crypto::Ring,
        origin: "https://staging.api-rs.edayaplus.com".into(),
        secret: edaya_crypto::token().unwrap(),
        version: "v1".into(),
        keys: [(
            "v1".into(),
            "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=".into(),
        )]
        .into(),
        #[cfg(feature = "local-fixtures")]
        fixture_mfa_subjects: None,
        registration: true,
        whatsapp: true,
        privileged_totp: false,
        admin_emails: vec![],
    };
    (config, IdentityStore(FixtureSql(db)))
}
fn call(action: &str, body: Value, token: &str) -> Call {
    Call {
        action: action.into(),
        body,
        ip: "local".into(),
        credential: token.into(),
        ..Default::default()
    }
}
fn fault(out: edaya_identity::domain::Result<Output>) -> Fault {
    out.err().expect("expected rejection")
}
#[edaya_foundation::scenario]
fn phone_cooldown_is_shared_across_challenges_and_resends() {
    let db = Database::open_in_memory().unwrap();
    let (config, store) = setup(&db);
    let mut svc = Service {
        config: &config,
        store: &store,
        now: 1_000,
    };
    let start = call(
        "otp/start",
        json!({"kind":"phone","value":"+2250100000012"}),
        "",
    );
    let first = svc.run(&start).unwrap();
    assert_eq!(first.body["channel"], "whatsapp");
    assert_eq!(first.body["nextResendAt"], 61_000);
    assert_eq!(first.body["actions"]["sms"], false);
    let resend = call(
        "otp/resend",
        json!({"challenge":first.body["challenge"],
        "action":"resend","requestId":"repeat"}),
        "",
    );
    svc.now = 60_999;
    assert_eq!(
        fault(svc.run(&start)).0,
        edaya_identity::domain::FailureKind::RateLimited
    );
    assert_eq!(
        fault(svc.run(&resend)).0,
        edaya_identity::domain::FailureKind::RateLimited
    );
    svc.now = 61_000;
    let second = svc.run(&resend).unwrap();
    assert_eq!(second.body["nextResendAt"], 181_000);
    assert!(svc.run(&resend).unwrap().delivery.is_none());
    svc.now = 181_000;
    assert_eq!(svc.run(&start).unwrap().body["nextResendAt"], 481_000);
}

#[cfg(feature = "local-fixtures")]
#[test]
fn captured_sms_requires_a_transport_and_respects_the_phone_cooldown() {
    let db = Database::open_in_memory().unwrap();
    let (mut config, store) = setup(&db);
    config.fixture_mfa_subjects = Some(vec![]);
    let mut svc = Service {
        config: &config,
        store: &store,
        now: 1_000,
    };
    let first = svc
        .run(&call(
            "otp/start",
            json!({"kind":"phone","value":"+2250100000012"}),
            "",
        ))
        .unwrap();
    assert_eq!(first.body["actions"]["sms"], true);
    let switch = call(
        "otp/resend",
        json!({"challenge":first.body["challenge"],"action":"sms","requestId":"switch"}),
        "",
    );
    assert_eq!(
        fault(svc.run(&switch)).0,
        edaya_identity::domain::FailureKind::RateLimited
    );
    svc.now = 61_000;
    let second = svc.run(&switch).unwrap();
    assert_eq!(second.body["channel"], "sms");
    assert_eq!(second.delivery.unwrap()["channel"], "sms");
    assert_eq!(second.body["nextResendAt"], 181_000);
    assert_ne!(second.body["challenge"], first.body["challenge"]);
}

fn login(svc: &Service<IdentityStore<FixtureSql<'_>>>, email: &str) -> Output {
    let start = svc
        .run(&call(
            "otp/start",
            json!({"kind":"email","value":email}),
            "",
        ))
        .unwrap();
    let id = &start.body["challenge"];
    let verify = call(
        "otp/verify",
        json!({"challenge":id,"code":start.delivery.unwrap()["code"]}),
        "",
    );
    let out = svc.run(&verify).unwrap();
    assert!(svc.run(&verify).is_err());
    if out.body["state"] != "registration_required" {
        return out;
    }
    let finish = call(
        "registration/complete",
        json!({"challenge":id,"proof":out.body["proof"]}),
        "",
    );
    let result = svc.run(&finish).unwrap();
    assert!(svc.run(&finish).is_err());
    result
}
#[edaya_foundation::scenario]
fn retries_do_not_reset_attempts() {
    let db = Database::open_in_memory().unwrap();
    let (config, store) = setup(&db);
    let mut svc = Service {
        config: &config,
        store: &store,
        now: 1000,
    };
    let c = call(
        "otp/start",
        json!({"kind":"email","value":"sample@example.test","requestId":"abc"}),
        "",
    );
    let first = svc.run(&c).unwrap();
    let id = &first.body["challenge"];
    let replay = svc.run(&c).unwrap();
    assert!(replay.delivery.is_none());
    assert_eq!(replay.body["challenge"], *id);
    let wrong = call("otp/verify", json!({"challenge":id,"code":"wrong"}), "");
    for _ in 0..4 {
        assert_eq!(fault(svc.run(&wrong)).1, "invalid_code")
    }
    let resend = call(
        "otp/resend",
        json!({"challenge":id,"requestId":"xyz","action":"resend"}),
        "",
    );
    assert_eq!(
        fault(svc.run(&resend)).0,
        edaya_identity::domain::FailureKind::RateLimited
    );
    svc.now += 60000;
    let next = svc.run(&resend).unwrap();
    let challenge = &next.body["challenge"];
    assert_ne!(challenge, id);
    assert_eq!(
        fault(svc.run(&call(
            "otp/verify",
            json!({"challenge":challenge,"code":"wrong"}),
            ""
        )))
        .1,
        "attempts_exhausted"
    );
    assert!(
        svc.run(&call(
            "otp/verify",
            json!({"challenge":challenge,"code":next.delivery.unwrap()["code"]}),
            ""
        ))
        .is_err()
    );
    assert_eq!(
        svc.run(&call("otp/status", json!({"challenge":id}), ""))
            .unwrap()
            .body["lifecycle"],
        "superseded"
    )
}
#[edaya_foundation::scenario]
fn identifier_challenge_bound_to_session_and_revoke_idempotent() {
    let db = Database::open_in_memory().unwrap();
    let (config, store) = setup(&db);
    let svc = Service {
        config: &config,
        store: &store,
        now: 2000,
    };
    let owner = login(&svc, "one@example.test");
    let t = owner.credential.unwrap();
    let id = &owner.body["account"]["id"];
    let other = login(&svc, "two@example.test").credential.unwrap();
    let code = svc
        .run(&call(
            "identifiers/start",
            json!({"kind":"phone","value":"+2250100000012"}),
            &t,
        ))
        .unwrap()
        .delivery
        .unwrap();
    let proof = json!({"challenge":code["challenge"],"code":code["code"]});
    assert_eq!(
        fault(svc.run(&call("otp/verify", proof.clone(), &other))).0,
        edaya_identity::domain::FailureKind::Unauthenticated
    );
    let link = svc.run(&call("otp/verify", proof, &t)).unwrap();
    assert_eq!(link.body["state"], "linked");
    let phone = &link.body["account"]["identifiers"][1];
    let select = json!({"identifierId":phone["id"]});
    svc.run(&call("identifiers/messaging-primary", select.clone(), &t))
        .unwrap();
    assert_eq!(
        svc.run(&call("primary", json!({"subjectId":id}), ""))
            .unwrap()
            .body["phone"],
        phone["value"]
    );
    let last = json!({"identifierId":owner.body["account"]["identifiers"][0]["id"]});
    assert_eq!(
        fault(svc.run(&call("identifiers/unlink", last, &t))).1,
        "recovery_identifier_required"
    );
    let revoke = call(
        "revoke",
        json!({"operator":"manager","command":{"subjectId":id,"requestId":"r1","reason":"testing"}}),
        "",
    );
    let event = svc.run(&revoke).unwrap().projection.unwrap();
    assert_eq!(svc.run(&revoke).unwrap().projection.unwrap(), event);
    assert_eq!(
        fault(svc.run(&call("session", json!({}), &t))).0,
        edaya_identity::domain::FailureKind::Unauthenticated
    );
    assert_eq!(store.sessions(id.as_str().unwrap(), svc.now).unwrap(), 0);
    assert_eq!(store.clean(svc.now).unwrap(), vec![event.clone()]);
    svc.run(&call("ack", event, "")).unwrap();
    assert!(store.clean(svc.now).unwrap().is_empty());
}
#[edaya_foundation::scenario]
fn snapshot_is_authenticated_and_one_time() {
    let db = Database::open_in_memory().unwrap();
    let (config, store) = setup(&db);
    let svc = Service {
        config: &config,
        store: &store,
        now: 1000,
    };
    let row = json!({"account":{"id":"acct","name":"A","createdAt":1,"status":"disabled","securityVersion":9,"identifiers":[{"kind":"email","id":"item","value":"test@example.test","messagingPrimary":true,"recoveryEligible":true,"verifiedAt":2}]},"providers":[],"terms":[]});
    let rows: Vec<snapshot::Row> = serde_json::from_value(json!([row])).unwrap();
    let sealed = snapshot::seal(&config, &rows, None).unwrap();
    let digest = crypto::sha(&sealed);
    assert!(!sealed.contains("example.test"));
    assert!(snapshot::read(&config, &sealed, "wrong").is_err());
    let mut changed = sealed.clone();
    changed.push('A');
    assert!(snapshot::read(&config, &changed, &crypto::sha(&changed)).is_err());
    let rows = snapshot::read(&config, &sealed, &digest).unwrap();
    assert!(svc.import(&rows, &digest, false).is_err());
    assert_eq!(svc.import(&rows, &digest, store.empty().unwrap()), Ok(1));
    assert_eq!(svc.import(&rows, &digest, store.empty().unwrap()), Ok(0));
    assert!(svc.import(&rows, "another", false).is_err());
    assert_eq!(
        store.get("account", "acct").unwrap().unwrap()["securityVersion"],
        9
    );
    let code = svc
        .run(&call(
            "otp/start",
            json!({"kind":"email","value":"test@example.test"}),
            "",
        ))
        .unwrap()
        .delivery
        .unwrap();
    assert_eq!(
        fault(svc.run(&call("otp/verify", code, ""))).1,
        "account_disabled"
    );
}
#[edaya_foundation::scenario]
fn teacher_codes_only_work_after_delivery_and_school_check() {
    let db = Database::open_in_memory().unwrap();
    let (config, store) = setup(&db);
    let svc = Service {
        config: &config,
        store: &store,
        now: 9000,
    };
    let a = login(&svc, "teacher@example.test").body["account"].clone();
    let target = json!({"accountId":a["id"],"teacherId":"teacher","schoolId":"eden"});
    let body = json!({"target":target,"expiries":{"week":500000},"issue":{"requestId":"issue","expiry":"week","identifierId":a["identifiers"][0]["id"]}});
    let msg = svc
        .run(&call("quick-code", body, ""))
        .unwrap()
        .delivery
        .unwrap();
    let mut auth = call(
        "teacher-code",
        json!({"code":msg["code"],"checkedTarget":target}),
        "",
    );
    assert!(svc.run(&auth).is_err());
    svc.run(&call(
        "quick-delivered",
        json!({"challenge":"issue","status":"accepted"}),
        "",
    ))
    .unwrap();
    assert!(svc.run(&auth).is_err());
    auth.teacher_eligible = true;
    let credential = svc.run(&auth).unwrap().credential.unwrap();
    let jwt = svc
        .run(&call(
            "access-token",
            json!({"resource":config.origin}),
            &credential,
        ))
        .unwrap();
    let verifier: edaya_http::bearer::Jwks = serde_json::from_value(svc.jwks().unwrap()).unwrap();
    let principal = verifier
        .verify(
            &format!("Bearer {}", jwt.body["accessToken"].as_str().unwrap()),
            &config.origin,
            &config.origin,
            9,
        )
        .unwrap();
    assert_eq!(principal.teacher_scope.unwrap().school_id.as_str(), "eden");
    let bearer = format!("Bearer {}", jwt.body["accessToken"].as_str().unwrap());
    assert!(
        verifier
            .verify(&bearer, &config.origin, &config.origin, 10)
            .is_ok()
    );
    assert!(
        verifier
            .verify(&bearer, &config.origin, &config.origin, 310)
            .is_err()
    );
    assert!(
        verifier
            .verify(&bearer, &config.origin, "different", 10)
            .is_err()
    );
    let (signed, _) = bearer.rsplit_once('.').unwrap();
    assert!(
        verifier
            .verify(&format!("{signed}.AA"), &config.origin, &config.origin, 10)
            .is_err()
    );
    assert_eq!(
        fault(svc.run(&call("totp/enroll", json!({}), &credential))).0,
        edaya_identity::domain::FailureKind::Unauthenticated
    )
}
#[edaya_foundation::scenario]
fn invitation_binds_contact_and_activates_after_acceptance() {
    let db = Database::open_in_memory().unwrap();
    let (config, store) = setup(&db);
    let svc = Service {
        config: &config,
        store: &store,
        now: 1000,
    };
    let review = json!({"id":"invite","schoolName":"Example","schoolId":"eden","maskedContact":"a***","kind":"staff","channel":"email","value":"a@example.test","expiresAt":100000});
    let ticket = svc
        .run(&call("claim-review", json!({"review":review}), ""))
        .unwrap()
        .body;
    assert_eq!(ticket["action"], "register");
    assert!(!ticket.to_string().contains("a@example.test"));
    let mut input = json!({"review":review,"claim":ticket["claim"],"requestId":"request"});
    input["review"]["value"] = json!("other@example.test");
    assert!(svc.run(&call("claim-prepare", input.clone(), "")).is_err());
    input["review"] = review;
    let prepared = svc.run(&call("claim-prepare", input.clone(), "")).unwrap();
    let id = prepared.body["subjectId"].as_str().unwrap();
    assert!(prepared.credential.is_none());
    assert_eq!(
        store.get("account", id).unwrap().unwrap()["status"],
        "pending_invitation"
    );
    input["accepted"] = json!(id);
    let accepted = svc.run(&call("claim-finish", input.clone(), "")).unwrap();
    assert!(accepted.credential.is_some());
    assert_eq!(
        store.get("account", id).unwrap().unwrap()["status"],
        "active"
    );
    assert!(svc.run(&call("claim-finish", input, "")).is_err())
}
#[edaya_foundation::scenario]
fn recovery_is_single_use_and_revokes_old_session_before_replacement() {
    let db = Database::open_in_memory().unwrap();
    let (config, store) = setup(&db);
    let mut svc = Service {
        config: &config,
        store: &store,
        now: 1_700_000_000_000,
    };
    let first = login(&svc, "owner@example.test");
    let id = first.body["account"]["id"].as_str().unwrap();
    let credential = first.credential.unwrap();
    let secret = config.seal("totp", "JBSWY3DPEHPK3PXP").unwrap();
    store.put("security",id,&json!({"secret":secret,"lastStep":7,"recoveryHashes":[crypto::sha("one-time-recovery")]}),0).unwrap();
    svc.now += 61_000;
    let pending = login(&svc, "owner@example.test");
    assert_eq!(pending.body["state"], "totp_required");
    let recovery = call(
        "recovery",
        json!({"challenge":pending.body["challenge"],"code":"one-time-recovery"}),
        "",
    );
    let replacement = svc.run(&recovery).unwrap();
    assert_eq!(replacement.body["state"], "enrollment_required");
    assert!(replacement.credential.is_none());
    assert!(svc.run(&recovery).is_err());
    assert!(svc.run(&call("session", json!({}), &credential)).is_err());
    assert_eq!(
        store.get("security", id).unwrap().unwrap()["recoveryHashes"],
        json!([])
    );
    let key = json!({"challenge":replacement.body["challenge"]});
    let setup = svc.run(&call("totp/enroll", key.clone(), "")).unwrap();
    let replay = svc.run(&call("totp/enroll", key, "")).unwrap();
    assert_eq!(setup.body["secret"], replay.body["secret"]);
    assert_ne!(setup.body["secret"], "JBSWY3DPEHPK3PXP");
    svc.now += 300_001;
    assert_eq!(
        fault(svc.run(&call(
            "totp/enroll",
            json!({"challenge":replacement.body["challenge"]}),
            ""
        )))
        .0,
        edaya_identity::domain::FailureKind::Unauthenticated
    );
}

fn migrated_user(config: &Config, id: &str) -> Value {
    let email = format!("{id}@example.test");
    json!({
        "account":{"id":id,"name":"Teacher","status":"active","securityVersion":3,"createdAt":1,
            "identifiers":[{"id":format!("contact-{id}"),"kind":"email","value":email,"verifiedAt":1,"recoveryEligible":true,"messagingPrimary":true}]},
        "security":{"secret":config.seal("totp","JBSWY3DPEHPK3PXP").unwrap(),"lastStep":31,"recoveryHashes":[crypto::sha("backup")]},
        "language":{"locale":"fr","version":3},
        "providers":[{"provider":"email","subject":id,"kind":"email","value":email}],
        "terms":[{"locale":"fr","version":"v3","documentHash":"v3-hash","acceptedAt":123}]
    })
}
#[edaya_foundation::scenario]
fn interrupted_migration_resumes_only_the_expected_batch_with_security_and_consent_preserved() {
    let db = Database::open_in_memory().unwrap();
    let (cfg, store) = setup(&db);
    let svc = Service {
        config: &cfg,
        store: &store,
        now: 1000,
    };
    let batch = |id: &str, next: Option<&str>| {
        let row = serde_json::from_value(migrated_user(&cfg, id)).unwrap();
        let encrypted = snapshot::seal(&cfg, &[row], next).unwrap();
        let digest = crypto::sha(&encrypted);
        (snapshot::read(&cfg, &encrypted, &digest).unwrap(), digest)
    };
    let (second, next) = batch("two", None);
    let (first, root) = batch("one", Some(&next));
    let (other, _) = batch("other", None);
    assert_eq!(svc.import(&first, &root, true), Ok(1));
    assert!(svc.import(&other, &root, false).is_err());
    assert!(store.get("account", "other").unwrap().is_none());
    assert!(store.get("snapshot", snapshot::TARGET).unwrap().is_none());
    assert_eq!(svc.import(&second, &root, false), Ok(1));
    assert_eq!(svc.import(&second, &root, false), Ok(0));
    assert!(store.get("progress", snapshot::TARGET).unwrap().is_none());
    for id in ["one", "two"] {
        let security = store.get("security", id).unwrap().unwrap();
        assert_eq!(security["lastStep"], 31);
        assert_eq!(security["recoveryHashes"], json!([crypto::sha("backup")]));
        assert_eq!(
            store.get("terms", &format!("{id}:v3")).unwrap().unwrap()["acceptedAt"],
            123
        );
        assert_eq!(
            store
                .get("provider", &format!("email:{id}@example.test"))
                .unwrap()
                .unwrap(),
            id
        );
        assert_eq!(
            store
                .get("outbox", &format!("language:{id}"))
                .unwrap()
                .unwrap()["locale"],
            "fr"
        );
    }
}
#[edaya_foundation::scenario]
fn inconsistent_identity_exports_are_rejected_before_import() {
    let db = Database::open_in_memory().unwrap();
    let (cfg, store) = setup(&db);
    let original = migrated_user(&cfg, "one");
    let valid = |list: Value| {
        let rows: Vec<snapshot::Row> = serde_json::from_value(list).unwrap();
        snapshot::validate(&cfg, &rows).is_ok()
    };
    assert!(valid(json!([original])));
    assert!(!valid(json!([original, original])));
    for (path, value) in [
        ("/account/identifiers/0/value", json!("Not Normalized")),
        ("/providers/0/value", json!("unknown@example.test")),
        ("/security/recoveryHashes/0", json!("not-a-digest")),
        (
            "/security/secret",
            json!(cfg.seal("totp", "invalid").unwrap()),
        ),
        ("/language/locale", json!("unsupported")),
    ] {
        let mut bad = original.clone();
        *bad.pointer_mut(path).unwrap() = value;
        assert!(!valid(json!([bad])), "{path}");
    }
    let mut duplicate = migrated_user(&cfg, "two");
    duplicate["account"]["identifiers"][0]["value"] =
        original["account"]["identifiers"][0]["value"].clone();
    assert!(!valid(json!([original, duplicate])));
    assert!(store.empty().unwrap());
}

#[edaya_foundation::scenario]
fn private_session_introspection_binds_the_session_id_to_the_active_subject() {
    let db = Database::open_in_memory().unwrap();
    let (config, store) = setup(&db);
    let svc = Service {
        config: &config,
        store: &store,
        now: 1000,
    };
    let a = login(&svc, "a@example.test");
    let b = login(&svc, "b@example.test");
    let check = |account: &Output| {
        svc.run(&call(
            "check-session",
            json!({"sid":a.body["session"]["id"],"sub":account.body["user"]["id"]}),
            "",
        ))
    };
    assert!(check(&a).unwrap().body["scope"].is_null());
    assert_eq!(fault(check(&b)).1, "reauthentication_required");
    svc.run(&call(
        "sign-out",
        json!({}),
        a.credential.as_deref().unwrap(),
    ))
    .unwrap();
    assert_eq!(fault(check(&a)).1, "reauthentication_required");
}

#[edaya_foundation::scenario]
fn social_verification_is_purpose_bound_and_registration_requires_an_invitation() {
    let db = Database::open_in_memory().unwrap();
    let (cfg, store) = setup(&db);
    let svc = Service {
        config: &cfg,
        store: &store,
        now: 1000,
    };
    for (kind, value) in [
        ("phone", "+2250100000012"),
        ("email", "guardian@example.org"),
    ] {
        let start = svc
            .run(&call("social-begin", json!({"provider":"apple"}), ""))
            .unwrap();
        let tx = &start.body["transaction"];
        let proof = call(
            "social-proof",
            json!({"transaction":tx,"provider":"apple","nonce":start.body["nonce"],"subject":kind}),
            "",
        );
        assert_eq!(
            svc.run(&proof).unwrap().body["state"],
            "contact_verification_required"
        );
        assert!(svc.run(&proof).is_err());
        let otp = svc
            .run(&call(
                "social/contact/start",
                json!({"transaction":tx,"kind":kind,"value":value}),
                "",
            ))
            .unwrap();
        let payload = json!({"transaction":tx,"challenge":otp.body["challenge"],"code":otp.delivery.unwrap()["code"]});
        assert!(svc.run(&call("otp/verify", payload.clone(), "")).is_err());
        let verified = svc
            .run(&call("social/contact/verify", payload, ""))
            .unwrap();
        assert_eq!(verified.body["state"], "registration_required");
        assert!(verified.credential.is_none());
        assert!(
            svc.run(&call("social-login", json!({"transaction":tx}), ""))
                .is_err()
        );
        assert_eq!(
            store.get("identifier", &format!("{kind}:{value}")).unwrap(),
            None
        );
        let result = svc
            .run(&call(
                "social-login",
                json!({"transaction":tx,"eligible":true}),
                "",
            ))
            .unwrap();
        let session = result.credential.unwrap();
        let link = call(
            "social-link",
            json!({"transaction":tx,"confirm":true}),
            &session,
        );
        assert!(svc.run(&link).is_err());
        let selection = json!({"transaction":tx,"invitationId":"first"});
        svc.run(&call("social-select-school", selection.clone(), &session))
            .unwrap();
        let resumed = svc
            .run(&call("social-context", json!({"transaction":tx}), &session))
            .unwrap();
        assert_eq!(resumed.body["selected"], "first");
        assert!(
            svc.run(&call(
                "social-select-school",
                json!({"transaction":tx,"invitationId":"second"}),
                &session
            ))
            .is_err()
        );
        for _ in 0..2 {
            svc.run(&call("social-school", selection.clone(), &session))
                .unwrap();
        }
        svc.run(&link).unwrap();
    }
}

#[edaya_foundation::scenario]
fn social_link_is_unique_and_revocation_invalidates_sessions() {
    let db = Database::open_in_memory().unwrap();
    let (cfg, store) = setup(&db);
    let svc = Service {
        config: &cfg,
        store: &store,
        now: 1000,
    };
    let a = login(&svc, "one@example.org");
    let other = login(&svc, "two@example.org").credential.unwrap();
    let session = a.credential.unwrap();
    let begin = |credential: &str| {
        let start = svc
            .run(&call(
                "social-begin",
                json!({"provider":"google","link":!credential.is_empty()}),
                credential,
            ))
            .unwrap();
        let tx = start.body["transaction"].clone();
        let proof = call(
            "social-proof",
            json!({"transaction":tx,"provider":"google","nonce":start.body["nonce"],"subject":"123"}),
            credential,
        );
        (tx, svc.run(&proof))
    };
    let (tx, result) = begin(&session);
    assert_eq!(result.unwrap().body["state"], "identity_link_required");
    assert!(
        svc.run(&call(
            "social-link",
            json!({"transaction":tx,"confirm":true}),
            &other
        ))
        .is_err()
    );
    svc.run(&call(
        "social-link",
        json!({"transaction":tx,"confirm":true}),
        &session,
    ))
    .unwrap();
    assert!(begin(&other).1.is_err());
    assert!(
        svc.run(&call("social-list", json!({}), &session))
            .unwrap()
            .body["google"]
            .is_object()
    );
    assert_eq!(
        svc.run(&call("social-list", json!({}), "expired"))
            .unwrap()
            .body,
        json!({})
    );
    let (tx, result) = begin("");
    assert_eq!(result.unwrap().body["state"], "linked_login");
    let social = svc
        .run(&call(
            "social-login",
            json!({"transaction":tx,"accountId":a.body["account"]["id"]}),
            "",
        ))
        .unwrap();
    assert_eq!(a.body["account"]["id"], social.body["account"]["id"]);
    svc.run(&call(
        "social-unlink",
        json!({"provider":"google"}),
        &session,
    ))
    .unwrap();
    assert!(
        svc.run(&call("session", json!({}), &social.credential.unwrap()))
            .is_err()
    );
    assert_eq!(
        begin("").1.unwrap().body["state"],
        "contact_verification_required"
    );
}

#[edaya_foundation::scenario]
fn social_contact_recovery_rotates_the_resumable_factor_and_expires() {
    let db = Database::open_in_memory().unwrap();
    let (config, store) = setup(&db);
    let mut svc = Service {
        config: &config,
        store: &store,
        now: 1_700_000_000_000,
    };
    let email = "guardian@example.org";
    let first = login(&svc, email);
    let id = first.body["account"]["id"].as_str().unwrap();
    let secret = config.seal("totp", "JBSWY3DPEHPK3PXP").unwrap();
    store
        .put(
            "security",
            id,
            &json!({"secret":secret,"recoveryHashes":[crypto::sha("one-time-recovery")]}),
            0,
        )
        .unwrap();
    svc.now += 61_000;
    let start = svc
        .run(&call("social-begin", json!({"provider":"google"}), ""))
        .unwrap();
    let tx = &start.body["transaction"];
    let context = call("social-context", json!({"transaction":tx}), "");
    svc.run(&call("social-proof",json!({"provider":"google","nonce":start.body["nonce"],"transaction":tx,"subject":"social-account"}),"")).unwrap();
    let start_contact = |value: &str| {
        call(
            "social/contact/start",
            json!({"transaction":tx,"kind":"email","value":value}),
            "",
        )
    };
    let verify = |otp: Output| {
        call(
            "social/contact/verify",
            json!({"transaction":tx,"challenge":otp.body["challenge"],"code":otp.delivery.unwrap()["code"]}),
            "",
        )
    };
    let wrong = svc.run(&start_contact("typo@example.org")).unwrap();
    let right = svc.run(&start_contact(email)).unwrap();
    assert!(svc.run(&verify(wrong)).is_err());
    assert_eq!(
        svc.run(&verify(right)).unwrap().body["state"],
        "account_verified"
    );
    svc.now += 300_001;
    assert_eq!(
        svc.run(&context).unwrap().body["state"],
        "contact_verification_required"
    );
    let fresh = svc.run(&start_contact(email)).unwrap();
    svc.run(&verify(fresh)).unwrap();
    let pending = svc
        .run(&call(
            "social-login",
            json!({"transaction":tx,"accountId":id}),
            "",
        ))
        .unwrap();
    assert_eq!(pending.body["state"], "totp_required");
    assert_eq!(pending.body["recoveryEligible"], true);
    let replacement = svc
        .run(&call(
            "recovery",
            json!({"challenge":pending.body["challenge"],"code":"one-time-recovery"}),
            "",
        ))
        .unwrap();
    assert_eq!(replacement.body["state"], "enrollment_required");
    let flow = svc.run(&context).unwrap();
    let factor = config
        .open("social-factor", flow.body["factor"].as_str().unwrap())
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&factor).unwrap(),
        replacement.body
    );
    svc.now += 300_001;
    assert!(svc.run(&context).is_err());
    svc.now += 300_001;
    assert!(svc.run(&context).is_err());
}
