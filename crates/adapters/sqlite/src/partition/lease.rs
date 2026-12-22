//! A subscription is registered in the same transaction as its snapshot.
//! Access changes must roll back until every affected live reader has either
//! invalidated its local lease or timed out. Never wait for the network in SQL.
use super::*;
use crate::common::encode;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Ticket {
    pub source: Key,
    pub target: Key,
    pub scope: String,
    pub token: i64,
    pub until: i64,
}
#[derive(Serialize, Deserialize)]
pub struct Lease {
    pub ticket: Ticket,
    pub payload: Value,
}

impl<D: Sql> Partition<'_, D> {
    pub fn subscribe(&self, target: &Key, scope: &str, resource: &str, at: i64) -> Result<Ticket> {
        self.key.check_peer(target)?;
        if !valid(scope) || !valid(resource) {
            return Err(Error::Forbidden);
        }
        // A new token for every refresh prevents an old acknowledgement
        // from unregistering a snapshot that arrived during invalidation.
        // The receiver stops serving before the source may discard a watch,
        // even if the two clocks differ by several seconds.
        let until = at + 300_000;
        let token=self.one("INSERT OR REPLACE INTO object_subscriptions(target,scope,resource,until_ms) VALUES(?,?,?,?) RETURNING cast(token AS text) AS doc",&[&target.name(),scope,resource,&until.to_string()])?.ok_or(Error::Storage)?;
        Ok(Ticket {
            source: self.key.clone(),
            target: target.clone(),
            scope: scope.into(),
            token,
            until,
        })
    }
    /// A fresh scope per request prevents concurrent replies from replacing
    /// each other's registration. Never extend either upstream lease.
    pub fn begin_thread(
        &self,
        target: &Key,
        request: &str,
        policy: &Ticket,
        school: &Ticket,
        at: i64,
    ) -> Result<Ticket> {
        let Key::SchoolNotifications(id) = self.key else {
            return Err(Error::Forbidden);
        };
        self.key.check_peer(target)?;
        if !matches!(target, Key::Conversation(..))
            || policy.source != Key::Platform
            || school.source != Key::School(id.clone())
            || policy.scope != "policy"
            || school.scope != "school"
        {
            return Err(Error::Forbidden);
        }
        self.check(policy, at)?;
        self.check(school, at)?;
        let until = (at + 15_000).min(policy.until).min(school.until);
        let scope = crate::generate_id();
        let token = self.one("INSERT INTO object_subscriptions(target,scope,resource,until_ms) VALUES(?,?,?,?) RETURNING cast(token AS text) AS doc",
            &[&target.name(), &scope, request, &until.to_string()])?.ok_or(Error::Storage)?;
        Ok(Ticket {
            source: self.key.clone(),
            target: target.clone(),
            scope,
            token,
            until,
        })
    }

    /// Only actions registered before the upstream invalidation can depend on it.
    pub fn threads_pending(&self, watermark: i64, at: i64) -> Result<bool> {
        if !matches!(self.key, Key::SchoolNotifications(_)) {
            return Err(Error::Forbidden);
        }
        self.db.execute(
            "DELETE FROM object_subscriptions WHERE token<=? AND until_ms<=?",
            &[&watermark.to_string(), &at.to_string()],
        )?;
        Ok(!self
            .db
            .documents(
                "SELECT '1' AS doc FROM object_subscriptions WHERE token<=? LIMIT 1",
                &[&watermark.to_string()],
            )?
            .is_empty())
    }

    pub fn changes(&self, at: i64) -> Result<Vec<Ticket>> {
        self.db.execute(
            "DELETE FROM object_subscriptions WHERE dirty=1 AND until_ms<=?",
            &[&at.to_string()],
        )?;
        self.db.documents("SELECT json_array(target,scope,token,until_ms) AS doc FROM object_subscriptions WHERE dirty=1 ORDER BY token LIMIT 32",&[])?.into_iter().map(|row|{
            let (target,scope,token,until):(String,String,i64,i64)=serde_json::from_str(&row).map_err(|_|Error::Storage)?;
            Ok(Ticket{source:self.key.clone(),target:Key::parse(&target)?,scope,token,until})
        }).collect()
    }
    // Tokens are AUTOINCREMENT. Even after every old watch is deleted, a
    // renewal racing the invalidation has a strictly higher token.
    pub fn subscription_watermark(&self) -> Result<i64> {
        self.one(
            "SELECT CAST(coalesce(max(token),0) AS TEXT) AS doc FROM object_subscriptions",
            &[],
        )?
        .ok_or(Error::Storage)
    }
    pub fn forget(&self, t: &Ticket) -> Result<()> {
        if &t.source != self.key {
            return Err(Error::Forbidden);
        }
        self.db.execute(
            "DELETE FROM object_subscriptions WHERE target=? AND scope=? AND token=?",
            &[&t.target.name(), &t.scope, &t.token.to_string()],
        )
    }
    pub fn invalidate(&self, t: &Ticket) -> Result<()> {
        self.key.check_peer(&t.source)?;
        if self.key != &t.target || t.token <= 0 {
            return Err(Error::Forbidden);
        }
        self.db.execute("INSERT INTO object_leases VALUES(?,?,?,0,NULL) ON CONFLICT(source,scope) DO UPDATE SET token=excluded.token,until_ms=0,payload=NULL WHERE token<=excluded.token",&[&t.source.name(),&t.scope,&t.token.to_string()])
    }
    pub fn install(&self, l: &Lease, at: i64) -> Result<bool> {
        let t = &l.ticket;
        self.key.check_peer(&t.source)?;
        if self.key != &t.target || t.token <= 0 || t.until <= at + 10_000 || l.payload.is_null() {
            return Err(Error::Forbidden);
        }
        self.db.execute("INSERT INTO object_leases VALUES(?,?,?,?,?) ON CONFLICT(source,scope) DO UPDATE SET token=excluded.token,until_ms=excluded.until_ms,payload=excluded.payload WHERE token<excluded.token",&[&t.source.name(),&t.scope,&t.token.to_string(),&t.until.to_string(),&encode(&l.payload)?])?;
        Ok(self
            .lease(&t.source, &t.scope, at)?
            .is_some_and(|r| r.ticket == *t))
    }
    pub fn lease(&self, source: &Key, scope: &str, at: i64) -> Result<Option<Lease>> {
        self.key.check_peer(source)?;
        let row:Option<(i64,i64,Value)>=self.one("SELECT json_array(token,until_ms,json(payload)) AS doc FROM object_leases WHERE source=? AND scope=? AND until_ms>? AND payload IS NOT NULL",&[&source.name(),scope,&(at+10_000).to_string()])?;
        Ok(row.map(|(token, until, payload)| Lease {
            ticket: Ticket {
                source: source.clone(),
                target: self.key.clone(),
                scope: scope.to_owned(),
                token,
                until,
            },
            payload,
        }))
    }
    pub fn check(&self, t: &Ticket, at: i64) -> Result<()> {
        if t.target != *self.key
            || self
                .lease(&t.source, &t.scope, at)?
                .is_none_or(|r| r.ticket != *t)
        {
            return Err(Error::Forbidden);
        }
        Ok(())
    }
}
