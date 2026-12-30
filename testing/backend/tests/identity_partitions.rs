use edaya_identity::{
    domain::Fault,
    ports::Store,
    services::{Call, Config, Output, Service, crypto},
};
use edaya_sqlite::{
    identity::{
        IdentityStore,
        plan::{Patch, Plan, Reads, identifier},
    },
    partition::Key,
};
use edaya_sqlite_native::Native;
use rusqlite::Connection;
use serde_json::{Value, json};
use std::collections::BTreeMap;

struct Harness {
    cfg: Config,
    db: BTreeMap<Key, Connection>,
    costs: Option<costs::Costs>,
    owner_accesses: usize,
    now: i64,
}
type Patches = BTreeMap<Key, Patch>;
impl Harness {
    fn new() -> Self {
        Self::configured(&edaya_crypto::Ring, edaya_crypto::token().unwrap())
    }

    fn configured(crypto: &'static dyn edaya_identity::ports::Crypto, secret: String) -> Self {
        Self {
            cfg: Config {
                crypto,
                origin: "https://example.test".into(),
                secret,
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
            },
            db: BTreeMap::new(),
            costs: None,
            owner_accesses: 0,
            now: 1000,
        }
    }
    fn store(&mut self, key: &Key) -> Native<'_> {
        self.owner_accesses += 1;
        Native(self.db.entry(key.clone()).or_insert_with(|| {
            let db = Connection::open_in_memory().unwrap();
            db.execute_batch(key.owner().schema()).unwrap();
            db
        }))
    }
    fn plan(
        &mut self,
        action: &str,
        body: Value,
        credential: &str,
    ) -> (Result<Output, Fault>, Patches) {
        let call = Call {
            action: action.into(),
            body,
            ip: "local".into(),
            credential: credential.into(),
            ..Default::default()
        };
        let mut cache = Reads::default();
        for execution in 0..32 {
            if let Some(costs) = &mut self.costs {
                costs.execution(execution);
            }
            let plan = Plan::new(&self.cfg, &call, &cache, &Value::Null);
            let result = Service {
                config: &self.cfg,
                store: &plan,
                now: self.now,
            }
            .run(&call);
            if let Some((owner, lookup)) = plan.missing() {
                let value = IdentityStore(self.store(&owner))
                    .get(&lookup.0, &lookup.1)
                    .unwrap();
                if let Some(costs) = &mut self.costs {
                    costs.read(&owner, &lookup, &value, self.now);
                }
                cache.insert(owner, lookup, value)
            } else {
                return (result, plan.patches());
            }
        }
        panic!("unstable read plan")
    }
    fn apply(&mut self, batch: Patches) -> bool {
        if !batch
            .iter()
            .all(|(key, p)| p.current(&self.store(key)).unwrap())
        {
            return false;
        }
        if let Some(costs) = &mut self.costs {
            costs.commit(&batch);
        }
        for (key, patch) in batch {
            patch.apply(&self.store(&key)).unwrap()
        }
        true
    }
    fn run(&mut self, action: &str, body: Value, cred: &str) -> Output {
        let (out, batch) = self.plan(action, body, cred);
        assert!(self.apply(batch));
        out.unwrap()
    }
}

#[test]
fn raced_registration_uses_one_claim_and_one_live_session() {
    let mut h = Harness::new();
    let start = h.run(
        "otp/start",
        json!({"kind":"email","value":"Example@test.org"}),
        "",
    );
    let challenge = &start.body["challenge"];
    let verification = h.run(
        "otp/verify",
        json!({"challenge":challenge,"code":start.delivery.unwrap()["code"]}),
        "",
    );
    let request = json!({"challenge":challenge,"proof":verification.body["proof"]});
    let (first, one) = h.plan("registration/complete", request.clone(), "");
    let (second, two) = h.plan("registration/complete", request.clone(), "");
    let (first, second) = (first.unwrap(), second.unwrap());
    assert_ne!(first.body["account"]["id"], second.body["account"]["id"]);
    assert!(h.apply(one));
    assert!(!h.apply(two));
    assert!(h.plan("registration/complete", request, "").0.is_err());
    let id = &first.body["account"]["id"];
    let account = Key::Account(id.as_str().unwrap().into());
    let contact = identifier(&h.cfg, "identifier", "email:example@test.org");
    assert!(h.db.keys().all(|k| !k.name().contains("test.org")));
    assert_eq!(
        IdentityStore(h.store(&contact))
            .get("identifier", "email:example@test.org")
            .unwrap()
            .as_ref(),
        Some(id)
    );
    let token = first.credential.unwrap();
    let session = h.run("session", json!({}), &token);
    assert_eq!(session.body["account"]["id"], *id);
    let sid = session.body["session"]["id"].as_str().unwrap();
    assert!(
        IdentityStore(h.store(&account))
            .get("sid", sid)
            .unwrap()
            .is_some()
    );
    let digest = crypto::sha(&token);
    let handle = identifier(&h.cfg, "handle", &digest);
    assert!(
        IdentityStore(h.store(&handle))
            .get("session", &digest)
            .unwrap()
            .is_none()
    );
    assert_eq!(
        IdentityStore(h.store(&handle))
            .get("handle", &digest)
            .unwrap()
            .as_ref(),
        Some(id)
    );
    h.run("sign-out", json!({}), &token);
    assert!(h.plan("session", json!({}), &token).0.is_err());
    assert!(
        IdentityStore(h.store(&handle))
            .get("handle", &digest)
            .unwrap()
            .is_none()
    );
}

#[test]
fn provider_ownership_race_and_revocation_are_serialized() {
    let mut h = Harness::new();
    let mut prepare = |value: &str| {
        let otp = h.run("otp/start", json!({"kind":"phone","value":value}), "");
        let login = h.run(
            "otp/verify",
            json!({"challenge":otp.body["challenge"],"code":otp.delivery.unwrap()["code"]}),
            "",
        );
        let session = login.credential.unwrap();
        let start = h.run(
            "social-begin",
            json!({"provider":"apple","link":true}),
            &session,
        );
        let tx = &start.body["transaction"];
        h.run("social-proof",json!({"provider":"apple","nonce":start.body["nonce"],"transaction":tx,"subject":"same-subject"}),&session);
        (session, json!({"transaction":tx,"confirm":true}))
    };
    let (a, first) = prepare("+2250100000012");
    let (b, second) = prepare("+2250100000013");
    let (ra, one) = h.plan("social-link", first, &a);
    let (rb, two) = h.plan("social-link", second.clone(), &b);
    assert!(ra.is_ok() && rb.is_ok());
    assert!(h.apply(one));
    assert!(!h.apply(two));
    assert!(h.plan("social-link", second.clone(), &b).0.is_err());
    let event = json!({"sub":"same-subject","event_time":1});
    h.run("social-apple-event", event.clone(), "");
    h.run("social-apple-event", event, "");
    assert!(h.plan("session", json!({}), &a).0.is_err());
    assert!(h.plan("session", json!({}), &b).0.is_ok());
    assert!(h.plan("social-link", second, &b).0.is_err());
}

#[path = "identity_partitions/costs.rs"]
mod costs;
