//! A leader persists the full participant set before a peer can prepare.
//! Prepared peers never infer abort from elapsed time. A leader alarm decides
//! abandoned operations and sends the same durable decision as a normal finish.
use super::*;
use crate::common::{digest, encode};
use serde_json::json;

pub const DECISIONS: &str = "_decision";
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Prepare {
    pub id: String,
    pub owners: Vec<Key>,
    pub deadline: i64,
    pub patch: Value,
}

impl Prepare {
    /// Check the participant list before the host schedules recovery.
    pub fn validate_for(&self, participant: &Key, now: i64) -> Result<()> {
        if self.owners.len() < 2
            || self.owners.len() > 128
            || !self.owners.contains(participant)
            || self.owners.windows(2).any(|w| w[0] >= w[1])
            || self.deadline > now + 60_000
            || !valid(&self.id)
        {
            return Err(Error::Forbidden);
        }
        for peer in &self.owners {
            if peer != participant {
                participant.check_peer(peer)?;
            }
        }
        Ok(())
    }
}

impl<D: Sql> Partition<'_, D> {
    pub fn pending(&self) -> Result<Option<Prepare>> {
        self.one(
            "SELECT record AS doc FROM object_prepared WHERE singleton=1",
            &[],
        )
    }
    pub fn available(&self) -> Result<bool> {
        Ok(self
            .db
            .documents("SELECT '1' AS doc FROM object_prepared", &[])?
            .is_empty())
    }
    pub fn stage(
        &self,
        p: &Prepare,
        now: i64,
        validate: impl FnOnce(&D, &Value) -> Result<bool>,
    ) -> Result<bool> {
        p.validate_for(self.key, now)?;
        if now >= p.deadline || self.decision(&p.id)?.is_some() {
            return Ok(false);
        }
        if let Some(current) = self.pending()? {
            return Ok(current == *p);
        }
        if !validate(self.db, &p.patch)? {
            return Ok(false);
        }
        self.db.execute(
            "INSERT INTO object_prepared VALUES(1,?,?)",
            &[&p.id, &encode(p)?],
        )?;
        if self.key == &p.owners[0] {
            self.schedule("leader", p.deadline)?;
        }
        Ok(true)
    }
    fn finish_local(
        &self,
        id: &str,
        source: &Key,
        commit: bool,
        apply: impl FnOnce(&D, &Value) -> Result<()>,
    ) -> Result<()> {
        let hash = digest(source)?;
        let decision = if commit {
            Decision::Commit
        } else {
            Decision::Abort
        };
        let current = self.prepare(id, &hash, &Value::Null)?;
        if current == Decision::Pending {
            let plan = self.pending()?.filter(|p| p.id == id);
            match plan {
                Some(p) if p.owners.first() == Some(source) => {
                    if commit {
                        apply(self.db, &p.patch)?;
                    }
                    self.db
                        .execute("DELETE FROM object_prepared WHERE operation=?", &[id])?;
                }
                // An abort can overtake a delayed prepare. The decision receipt
                // must persist even when the local participant has no lock.
                None if !commit => {}
                _ => return Err(Error::Forbidden),
            }
        }
        self.decide(id, &hash, decision, &Value::Null)
    }
    pub fn finish(
        &self,
        id: &str,
        commit: bool,
        now: i64,
        apply: impl FnOnce(&D, &Value) -> Result<()>,
    ) -> Result<bool> {
        if let Some((hash, prior, _)) = self.decision(id)? {
            if hash != digest(self.key)? {
                return Err(Error::Forbidden);
            }
            return Ok(prior == Decision::Commit);
        }
        let p = self
            .pending()?
            .filter(|p| p.id == id && p.owners.first() == Some(self.key))
            .ok_or(Error::Forbidden)?;
        let commit = commit && now < p.deadline;
        self.finish_local(id, self.key, commit, apply)?;
        self.complete("leader", p.deadline)?;
        for (i, target) in p.owners.iter().enumerate().skip(1) {
            self.enqueue(
                target,
                DECISIONS,
                &format!("txn/{id}/{i}"),
                id,
                &json!(commit),
                now,
            )?;
        }
        Ok(commit)
    }
    pub fn recover(&self, now: i64) -> Result<()> {
        if let Some(p) = self.pending()?
            && p.owners.first() == Some(self.key)
            && p.deadline <= now
        {
            self.finish(&p.id, false, now, |_, _| Err(Error::Storage))?;
        }
        Ok(())
    }
    pub fn deliver_decision(
        &self,
        event: &Event,
        apply: impl FnOnce(&D, &Value) -> Result<()>,
    ) -> Result<Outcome> {
        if event.stream != DECISIONS || !event.id.starts_with("txn/") {
            return Err(Error::Forbidden);
        }
        self.receive_with(event, |_, e| {
            self.finish_local(
                &e.correlation,
                &e.source,
                e.payload.as_bool().ok_or(Error::Forbidden)?,
                apply,
            )
        })
    }
    pub fn acknowledged(&self, id: &str) -> Result<bool> {
        Ok(self.db.documents("SELECT '1' AS doc FROM object_outbox WHERE correlation=? AND delivered IS NULL LIMIT 1",&[id])?.is_empty())
    }
}
