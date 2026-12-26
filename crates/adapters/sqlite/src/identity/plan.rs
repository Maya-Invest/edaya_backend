//! Replay the pure identity service over request-local reads. A missed read
//! suspends the plan before persistence. No provider call or write runs during
//! planning. Only the final plan, including failed-attempt counters, can commit.
use super::IdentityStore;
use crate::{Sql, partition::Key};
use edaya_identity::{
    domain::{Result, STORAGE},
    ports::Store,
    services::{Call, Config},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{cell::RefCell, collections::BTreeMap};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Lookup(pub String, pub String);
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Patch {
    pub reads: Vec<(Lookup, Option<Value>)>,
    pub updates: Vec<(Lookup, Option<Value>, i64)>,
}
impl Patch {
    pub fn updated_mut(&mut self, kind: &str, id: &str) -> Result<&mut Value> {
        self.updates
            .iter_mut()
            .find(|(key, _, _)| key.0 == kind && key.1 == id)
            .and_then(|(_, row, _)| row.as_mut())
            .ok_or(STORAGE)
    }
    pub fn current<D: Sql>(&self, db: &D) -> Result<bool> {
        let store = IdentityStore(db);
        for (Lookup(kind, key), expected) in &self.reads {
            if &store.get(kind, key)? != expected {
                return Ok(false);
            }
        }
        Ok(true)
    }
    pub fn apply<D: Sql>(&self, db: &D) -> Result<()> {
        let store = IdentityStore(db);
        for (Lookup(kind, key), value, expires) in &self.updates {
            match value {
                Some(v) => store.put(kind, key, v, *expires)?,
                None => store.remove(kind, key)?,
            }
        }
        Ok(())
    }
}
pub fn identifier(cfg: &Config, kind: &str, key: &str) -> Key {
    let domain = match kind {
        "identifier" | "provider" => "contact",
        "latest" | "cooldown" => "destination",
        "quick_active" | "quick_latest" => "quick_slot",
        other => other,
    };
    Key::Identifier(domain.to_owned(), cfg.digest(&format!("v1/{domain}/{key}")))
}

#[derive(Default)]
pub struct Reads(BTreeMap<(Key, Lookup), Option<Value>>);
impl Reads {
    pub fn insert(&mut self, owner: Key, lookup: Lookup, value: Option<Value>) {
        self.0.insert((owner, lookup), value);
    }
}
type Changes = BTreeMap<(Key, Lookup), (Option<Value>, i64)>;
pub struct Plan<'a> {
    cfg: &'a Config,
    call: &'a Call,
    reads: &'a Reads,
    signing: &'a Value,
    missed: RefCell<Option<(Key, Lookup)>>,
    changes: RefCell<Changes>,
    session_owner: RefCell<Option<Key>>,
}
impl<'a> Plan<'a> {
    pub fn new(cfg: &'a Config, call: &'a Call, reads: &'a Reads, signing: &'a Value) -> Self {
        Self {
            cfg,
            call,
            reads,
            signing,
            missed: RefCell::default(),
            changes: RefCell::default(),
            session_owner: RefCell::default(),
        }
    }
    pub fn missing(&self) -> Option<(Key, Lookup)> {
        self.missed.borrow().clone()
    }
    pub fn patches(self) -> BTreeMap<Key, Patch> {
        let mut result = BTreeMap::<Key, Patch>::new();
        let writes = self.changes.into_inner();
        if writes.is_empty() {
            return result;
        }
        for ((owner, k), v) in &self.reads.0 {
            if k.0 != "sessions" {
                result
                    .entry(owner.clone())
                    .or_default()
                    .reads
                    .push((k.clone(), v.clone()));
            }
        }
        for ((owner, k), (v, expires)) in writes {
            let patch = result.entry(owner).or_default();
            if matches!(
                k.0.as_str(),
                "quick_digest" | "handle" | "sid" | "account" | "session" | "pending" | "otp"
            ) && v.is_some()
                && !patch.reads.iter().any(|r| r.0 == k)
            {
                patch.reads.push((k.clone(), None));
            }
            patch.updates.push((k, v, expires));
        }
        result
    }
    fn read(&self, owner: Key, kind: &str, key: &str) -> Result<Option<Value>> {
        let address = (owner, Lookup(kind.to_owned(), key.to_owned()));
        if let Some((v, _)) = self.changes.borrow().get(&address) {
            return Ok(v.clone());
        }
        if let Some(v) = self.reads.0.get(&address) {
            return Ok(v.clone());
        }
        // Fresh random values must be checked at commit, never fetched on
        // replay (a new execution draws a different random value).
        if kind == "quick_digest"
            || (kind == "security"
                && self
                    .changes
                    .borrow()
                    .contains_key(&(address.0.clone(), Lookup("account".into(), key.into())))
                && !self
                    .reads
                    .0
                    .contains_key(&(address.0.clone(), Lookup("account".into(), key.into()))))
        {
            return Ok(None);
        }
        *self.missed.borrow_mut() = Some(address);
        Err(STORAGE)
    }
    fn owner(&self, kind: &str, key: &str, v: &Value) -> Result<Key> {
        let id = match kind {
            "account" | "language" | "security" | "sessions" => key,
            "audit" => v["accountId"].as_str().ok_or(STORAGE)?,
            "terms" => v["accountId"]
                .as_str()
                .or_else(|| key.split_once(':').map(|p| p.0))
                .ok_or(STORAGE)?,
            "outbox" => {
                let row = if v.is_null() { &self.call.body } else { v };
                row["accountId"]
                    .as_str()
                    .or_else(|| row["resourceId"].as_str())
                    .ok_or(STORAGE)?
            }
            "session" => {
                if let Some(id) = v["accountId"].as_str() {
                    id
                } else {
                    return self.session_owner.borrow().clone().ok_or(STORAGE);
                }
            }
            "sid" => return self.session_owner.borrow().clone().ok_or(STORAGE),
            "identifier" | "provider" | "provider_link" | "external_v1" | "social_flow"
            | "request" | "pending" | "claim" | "quick" | "quick_active" | "quick_latest"
            | "quick_digest" | "rate" | "latest" | "cooldown" | "otp" | "revoke" => {
                return Ok(identifier(self.cfg, kind, key));
            }
            _ => return Err(STORAGE),
        };
        Ok(Key::Account(id.to_owned()))
    }
    fn write(&self, kind: &str, key: &str, value: Option<Value>, expires: i64) -> Result<()> {
        let owner = self.owner(kind, key, value.as_ref().unwrap_or(&Value::Null))?;
        let mut changes = self.changes.borrow_mut();
        if kind == "session" {
            *self.session_owner.borrow_mut() = Some(owner.clone());
            changes.insert(
                (
                    identifier(self.cfg, "handle", key),
                    Lookup("handle".into(), key.into()),
                ),
                (value.as_ref().map(|s| s["accountId"].clone()), expires),
            );
        }
        changes.insert((owner, Lookup(kind.into(), key.into())), (value, expires));
        Ok(())
    }
}
impl Store for Plan<'_> {
    fn get(&self, kind: &str, key: &str) -> Result<Option<Value>> {
        if kind == "key" && key == "signing" {
            return Ok(Some(self.signing.clone()));
        }
        if kind == "session" {
            let Some(id) = self.read(identifier(self.cfg, "handle", key), "handle", key)? else {
                return Ok(None);
            };
            *self.session_owner.borrow_mut() =
                Some(Key::Account(id.as_str().ok_or(STORAGE)?.into()));
        }
        let owner = self.owner(kind, key, &Value::Null)?;
        if kind == "quick_digest"
            && self.call.action != "quick-code"
            && !self
                .reads
                .0
                .contains_key(&(owner.clone(), Lookup(kind.into(), key.into())))
        {
            *self.missed.borrow_mut() = Some((owner, Lookup(kind.into(), key.into())));
            return Err(STORAGE);
        }
        self.read(owner, kind, key)
    }
    fn put(&self, kind: &str, key: &str, value: &Value, expires: i64) -> Result<()> {
        self.write(kind, key, Some(value.clone()), expires)
    }
    fn remove(&self, kind: &str, key: &str) -> Result<()> {
        self.write(kind, key, None, 0)
    }
    fn sessions(&self, account: &str, _: i64) -> Result<usize> {
        serde_json::from_value(self.get("sessions", account)?.unwrap_or(json!(0)))
            .map_err(|_| STORAGE)
    }
}
