use super::*;
use crate::common::encode;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Decision {
    Pending,
    Commit,
    Abort,
}
impl Decision {
    fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Commit => "commit",
            Self::Abort => "abort",
        }
    }
}

impl<D: Sql> Partition<'_, D> {
    pub fn decision(&self, id: &str) -> Result<Option<(String, Decision, Value)>> {
        self.one("SELECT json_array(digest,outcome,json(result)) AS doc FROM object_decisions WHERE operation=?", &[id])
    }
    pub fn prepare(&self, id: &str, digest: &str, plan: &Value) -> Result<Decision> {
        if !valid(id) || !valid(digest) {
            return Err(Error::Forbidden);
        }
        self.db.execute(
            "INSERT OR IGNORE INTO object_decisions VALUES(?,?,'pending',?)",
            &[id, digest, &encode(plan)?],
        )?;
        let (prior, decision, _) = self.decision(id)?.ok_or(Error::Storage)?;
        if prior != digest {
            return Err(Error::Conflict(
                "COMMAND_REPLAY_CONFLICT",
                "Changed command input".into(),
            ));
        }
        Ok(decision)
    }
    pub fn decide(&self, id: &str, digest: &str, outcome: Decision, result: &Value) -> Result<()> {
        if outcome == Decision::Pending {
            return Err(Error::Forbidden);
        }
        let value = encode(result)?;
        self.db.execute("UPDATE object_decisions SET outcome=?,result=? WHERE operation=? AND digest=? AND outcome='pending'",
            &[outcome.as_str(),&value,id,digest])?;
        if self
            .decision(id)?
            .is_some_and(|(d, state, body)| d == digest && state == outcome && body == *result)
        {
            Ok(())
        } else {
            Err(Error::Forbidden)
        }
    }
    pub fn barrier(&self, scope: &str) -> Result<Option<(i64, String, i64)>> {
        self.one(
            "SELECT json_array(epoch,operation,blocked) AS doc FROM object_barriers WHERE scope=?",
            &[scope],
        )
    }
    /// Only the operation that placed a fence can release it. Keep the last
    /// epoch even after release so a delayed prepare cannot reinstate a fence.
    pub fn fence(&self, scope: &str, epoch: i64, operation: &str) -> Result<()> {
        if epoch < 1 || !valid(scope) || !valid(operation) {
            return Err(Error::Forbidden);
        }
        self.db.execute("INSERT INTO object_barriers VALUES(?,?,?,1) ON CONFLICT(scope) DO UPDATE SET epoch=excluded.epoch,operation=excluded.operation,blocked=1 WHERE blocked=0 AND epoch<excluded.epoch",
            &[scope,&epoch.to_string(),operation])?;
        if self
            .barrier(scope)?
            .is_some_and(|(e, id, b)| e == epoch && id == operation && b == 1)
        {
            Ok(())
        } else {
            Err(Error::Forbidden)
        }
    }
    pub fn release(&self, scope: &str, epoch: i64, operation: &str) -> Result<()> {
        self.db.execute(
            "UPDATE object_barriers SET blocked=0 WHERE scope=? AND epoch=? AND operation=?",
            &[scope, &epoch.to_string(), operation],
        )?;
        if self
            .barrier(scope)?
            .is_some_and(|(e, id, b)| e == epoch && id == operation && b == 0)
        {
            Ok(())
        } else {
            Err(Error::Forbidden)
        }
    }
    pub fn authorize(&self, scope: &str, min_epoch: i64) -> Result<()> {
        match self.barrier(scope)? {
            Some((e, _, 0)) if e >= min_epoch => Ok(()),
            None if min_epoch == 0 => Ok(()),
            _ => Err(Error::Forbidden),
        }
    }
}
