//! Native cost of missing reads in the generic Identity planner. Specialized
//! Worker renewal, provider calls and distributed commit transport are outside it.
use super::*;
use edaya_identity::{
    domain::{REAUTH, Result},
    ports::{Crypto, Signer},
};
use edaya_sqlite::{identity::plan::Lookup, partition::VERSION};
use std::cell::Cell;

#[derive(Debug, Default, PartialEq)]
pub(super) struct Costs {
    initial: usize,
    reruns: usize,
    account: usize,
    identifier: usize,
    kinds: BTreeMap<String, usize>,
    request_bytes: usize,
    response_bytes: usize,
    commits: usize,
    writes: usize,
    retries: usize,
}

impl Costs {
    // One measured command per sample. A fresh plan after the failed
    // comparison starts a retry. Missing reads stay within one attempt.
    pub(super) fn execution(&mut self, index: usize) {
        if index == 0 {
            self.retries += usize::from(self.initial > 0);
            self.initial += 1;
        } else {
            self.reruns += 1;
        }
    }

    pub(super) fn read(&mut self, owner: &Key, lookup: &Lookup, value: &Option<Value>, at: i64) {
        match owner {
            Key::Account(_) => self.account += 1,
            Key::Identifier(..) => self.identifier += 1,
            _ => panic!("unexpected Identity owner"),
        }
        *self.kinds.entry(lookup.0.clone()).or_default() += 1;
        // Mirror the private partition Envelope and Identity Read reply.
        // Only count compact JSON bodies, excluding HTTP framing and commits.
        let request = json!({"version": VERSION, "target": owner,
            "request": {"identity": {"read": [lookup, at]}}});
        self.request_bytes += request.to_string().len();
        self.response_bytes += json!({"value": value}).to_string().len();
    }

    // Allow ~25% growth for new fields. Read and write counts are exact.
    fn check_bytes(&self, requests: usize, responses: usize) {
        assert!((1..=requests).contains(&self.request_bytes));
        assert!((1..=responses).contains(&self.response_bytes));
    }

    pub(super) fn commit(&mut self, batch: &Patches) {
        if !batch.is_empty() {
            self.commits += 1;
            self.writes += batch.values().map(|p| p.updates.len()).sum::<usize>();
        }
    }
}

// Each fresh database gets the same sequence. Never request randomness for
// diagnostics, or emit a credential, key, payload or individual lookup.
struct Synthetic;
thread_local! { static DRAWS: Cell<u8> = const { Cell::new(0) }; }
impl Crypto for Synthetic {
    fn fill(&self, bytes: &mut [u8]) -> Result<()> {
        DRAWS.set(DRAWS.get().checked_add(1).unwrap());
        bytes.fill(DRAWS.get());
        Ok(())
    }
    fn generate_signing_key(&self) -> Result<Vec<u8>> {
        panic!("unexpected signing key generation")
    }
    fn signer(&self, _: &[u8]) -> Result<Box<dyn Signer>> {
        panic!("unexpected signing")
    }
}

fn profile(label: &str, flow: impl Fn(&mut Harness, Option<Costs>) -> Value) -> Costs {
    let sample = |enabled: bool| {
        DRAWS.set(0);
        let mut h = Harness::configured(&Synthetic, "x".repeat(32));
        let output = flow(&mut h, enabled.then(Costs::default));
        let changes = h.db.values().map(Connection::total_changes).sum::<u64>();
        ((output, h.owner_accesses, changes, DRAWS.get()), h.costs)
    };
    let (baseline, _) = sample(false);
    let (observed, costs) = sample(true);
    let (repeat, repeated) = sample(true);
    // Compare complete results and actual fixture effects without printing them.
    assert!(baseline == observed && observed == repeat);
    assert_eq!(costs, repeated);
    let costs = costs.unwrap();
    eprintln!("{label} {costs:?}");
    costs
}

#[test]
fn rejected_context_needs_no_replays() {
    let costs = profile("context", |h, meter| {
        h.costs = meter;
        let (result, patches) = h.plan("context", json!({}), "");
        assert!(matches!(result, Err(REAUTH)) && patches.is_empty());
        Value::Null
    });
    assert_eq!(
        costs,
        Costs {
            initial: 1,
            ..Default::default()
        }
    );
}

fn invited(h: &mut Harness) -> (Value, Output) {
    let start = h.run("social-begin", json!({"provider":"apple"}), "");
    let tx = &start.body["transaction"];
    h.run(
        "social-proof",
        json!({
            "provider": "apple", "transaction": tx,
            "nonce": start.body["nonce"], "subject": "fixture"
        }),
        "",
    );
    let otp = h.run(
        "social/contact/start",
        json!({"transaction":tx,"kind":"email","value":"user@example.test"}),
        "",
    );
    h.run(
        "social/contact/verify",
        json!({
            "transaction": tx, "challenge": otp.body["challenge"],
            "code": otp.delivery.unwrap()["code"]
        }),
        "",
    );
    let login = h.run(
        "social-login",
        json!({"transaction":tx,"eligible":true}),
        "",
    );
    (tx.clone(), login)
}

#[test]
fn existing_account_signs_in() {
    let costs = profile("otp/verify", |h, meter| {
        let (_, account) = invited(h);
        h.now += 60_001;
        let challenge = h.run(
            "otp/start",
            json!({"kind":"email","value":"user@example.test"}),
            "",
        );
        h.costs = meter;
        let login = h.run(
            "otp/verify",
            json!({
                "challenge": challenge.body["challenge"],
                "code": challenge.delivery.unwrap()["code"]
            }),
            "",
        );
        assert!(
            login.body["state"] == "complete" && login.body["account"] == account.body["account"]
        );
        assert!(login.credential.is_some() && login.credential != account.credential);
        json!(login)
    });
    assert_eq!(
        (costs.initial, costs.reruns, costs.identifier, costs.account),
        (1, 5, 3, 2)
    );
    assert_eq!((costs.commits, costs.writes, costs.retries), (1, 7, 0));
    costs.check_bytes(1200, 1000);
}

#[test]
fn invitation_selection_survives_replanning() {
    let costs = profile("social-select-school", |h, meter| {
        let (tx, account) = invited(h);
        let session = account.credential.unwrap();
        h.costs = meter;
        let choice = h.run(
            "social-select-school",
            json!({"transaction":tx,"invitationId":"first"}),
            &session,
        );
        assert!(choice.body["state"] == "school_link_required");
        let costs = h.costs.take();
        let resumed = h.run("social-context", json!({"transaction":tx}), &session);
        assert!(resumed.body["selected"] == "first");
        h.costs = costs;
        json!([choice, resumed])
    });
    assert_eq!(
        (costs.initial, costs.reruns, costs.identifier, costs.account),
        (1, 4, 2, 2)
    );
    assert_eq!((costs.commits, costs.writes, costs.retries), (1, 1, 0));
    costs.check_bytes(1100, 1600);
}

#[test]
fn stale_language_selection_must_retry_without_writing() {
    let costs = profile("notification-language/select", |h, meter| {
        let (_, account) = invited(h);
        let session = account.credential.unwrap();
        let action = "notification-language/select";
        let (other, competing) = h.plan(action, json!({"locale":"fr"}), &session);
        assert!(other.is_ok());
        h.costs = meter;
        let (first, stale) = h.plan(action, json!({"locale":"en"}), &session);
        let first = first.unwrap();
        let costs = h.costs.take();
        assert!(h.apply(competing));
        let before = h.db.values().map(Connection::total_changes).sum::<u64>();
        h.costs = costs;
        assert!(!h.apply(stale));
        assert_eq!(
            before,
            h.db.values().map(Connection::total_changes).sum::<u64>()
        );
        let retry = h.run(action, json!({"locale":"en"}), &session);
        assert!(first.projection.as_ref().unwrap()["version"] == 1);
        assert_eq!(retry.projection.as_ref().unwrap()["version"], 2);
        assert_eq!(retry.body["locale"], "en");
        json!([first, retry])
    });
    assert_eq!(
        (costs.initial, costs.reruns, costs.identifier, costs.account),
        (2, 10, 2, 8)
    );
    assert_eq!((costs.commits, costs.writes, costs.retries), (1, 2, 1));
    costs.check_bytes(2450, 1750);
}
