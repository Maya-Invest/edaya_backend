use edaya_identity::{Call, Config, Fault, Output, Service, Store, crypto, snapshot};
use edaya_sqlite::{
    Sql,
    identity::{IdentityStore, SCHEMA},
};
use rusqlite::{Connection, params_from_iter};
use serde_json::{Value, json};
struct Db(Connection);
impl Sql for Db {
    fn execute(&self, sql: &str, args: &[&str]) -> edaya_domain::Result<()> {
        self.0.execute(sql, params_from_iter(args)).unwrap();
        Ok(())
    }
    fn documents(&self, sql: &str, args: &[&str]) -> edaya_domain::Result<Vec<String>> {
        Ok(self
            .0
            .prepare(sql)
            .unwrap()
            .query_map(params_from_iter(args), |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap())
    }
}
fn setup() -> (Config, IdentityStore<Db>) {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(SCHEMA).unwrap();
    let config = Config {
        origin: "https://staging.api-rs.edayaplus.com".into(),
        secret: crypto::token().unwrap(),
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
    (config, IdentityStore(Db(db)))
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
fn fault(out: edaya_identity::Result<Output>) -> Fault {
    out.err().expect("expected rejection")
}
#[test]
fn phone_cooldown_is_shared_across_challenges_and_resends() {
    let (config, store) = setup();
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
    assert_eq!(fault(svc.run(&start)).0, 429);
    assert_eq!(fault(svc.run(&resend)).0, 429);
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
    let (mut config, store) = setup();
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
    assert_eq!(fault(svc.run(&switch)).0, 429);
    svc.now = 61_000;
    let second = svc.run(&switch).unwrap();
    assert_eq!(second.body["channel"], "sms");
    assert_eq!(second.delivery.unwrap()["channel"], "sms");
    assert_eq!(second.body["nextResendAt"], 181_000);
    assert_ne!(second.body["challenge"], first.body["challenge"]);
}

fn login(svc: &Service<IdentityStore<Db>>, email: &str) -> Output {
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
#[test]
fn retries_do_not_reset_attempts() {
    let (config, store) = setup();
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
    assert_eq!(fault(svc.run(&resend)).0, 429);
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
#[test]
fn identifier_challenge_bound_to_session_and_revoke_idempotent() {
    let (config, store) = setup();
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
        401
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
    assert_eq!(fault(svc.run(&call("session", json!({}), &t))).0, 401);
    assert_eq!(store.sessions(id.as_str().unwrap(), svc.now).unwrap(), 0);
    assert_eq!(store.clean(svc.now).unwrap(), vec![event.clone()]);
    svc.run(&call("ack", event, "")).unwrap();
    assert!(store.clean(svc.now).unwrap().is_empty());
}
#[test]
fn snapshot_is_authenticated_and_one_time() {
    let (config, store) = setup();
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
#[test]
fn teacher_codes_only_work_after_delivery_and_school_check() {
    let (config, store) = setup();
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
        401
    )
}
#[test]
fn invitation_binds_contact_and_activates_after_acceptance() {
    let (config, store) = setup();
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
#[test]
fn recovery_is_single_use_and_revokes_old_session_before_replacement() {
    let (config, store) = setup();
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
        401
    );
}
