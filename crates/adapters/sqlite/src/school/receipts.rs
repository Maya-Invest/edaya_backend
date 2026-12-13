//! Deduplicate retried writes in the same transaction as the command.
use crate::{
    Sql, Store,
    common::{digest, encode},
};
use edaya_school::domain::{Error, Instant, Profile, Result};
use serde::{Serialize, de::DeserializeOwned};

pub(super) struct Receipt {
    key: String,
    hash: String,
    pub(super) action: &'static str,
}

impl Receipt {
    pub(super) fn new(
        p: &Profile,
        action: &'static str,
        id: &str,
        cmd: &impl Serialize,
    ) -> Result<Self> {
        Ok(Self {
            key: digest(&(&p.school_id, p.kind, &p.actor_id, &p.subject_id, action, id))?,
            hash: digest(cmd)?,
            action,
        })
    }
    pub(super) fn read<T: DeserializeOwned>(&self, repo: &Store<impl Sql>) -> Result<Option<T>> {
        let result: Option<(String, T)> = repo
            .query(
                "SELECT json_array(digest,json(result)) AS doc FROM command_receipts WHERE scope=?",
                &[&self.key],
            )?
            .pop();
        match result {
            Some((hash, _)) if hash != self.hash => Err(Error::Conflict(
                "COMMAND_REPLAY_CONFLICT",
                "Request identity was already used with different input".into(),
            )),
            Some((_, result)) => Ok(Some(result)),
            None => Ok(None),
        }
    }
    pub(super) fn write(
        &self,
        repo: &Store<impl Sql>,
        p: &Profile,
        result: &impl Serialize,
        id: &str,
        now: Instant,
    ) -> Result<()> {
        repo.0.execute(
            "INSERT INTO command_receipts(scope,digest,result) VALUES(?,?,?)",
            &[&self.key, &self.hash, &encode(result)?],
        )?;
        repo.0.execute(
            "INSERT INTO command_audit(scope,action,actor,resource,recorded_at) VALUES(?,?,?,?,?)",
            &[
                &self.key,
                self.action,
                p.actor_id.as_str(),
                id,
                &now.to_rfc3339(),
            ],
        )
    }
    pub(super) fn event(&self, repo: &Store<impl Sql>, event: &str, id: &str) -> Result<()> {
        repo.0.execute(
            "INSERT INTO command_outbox(scope,event,resource) VALUES(?,?,?)",
            &[&self.key, event, id],
        )
    }
}
