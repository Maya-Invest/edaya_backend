use super::Sql;
use edaya_identity::{Result, STORAGE, Store};
use serde_json::Value;

pub const SCHEMA:&str="
CREATE TABLE IF NOT EXISTS identity_rows(
 kind TEXT NOT NULL, key TEXT NOT NULL, doc TEXT NOT NULL CHECK(json_valid(doc)), expires INTEGER NOT NULL,
 PRIMARY KEY(kind,key)
);
CREATE INDEX IF NOT EXISTS identity_ttl ON identity_rows(expires) WHERE expires>0;
CREATE INDEX IF NOT EXISTS identity_sessions ON identity_rows(json_extract(doc,'$.accountId'),expires) WHERE kind='session';
";
pub struct IdentityStore<D>(pub D);
impl<D: Sql> IdentityStore<D> {
    pub fn empty(&self) -> Result<bool> {
        Ok(self
            .0
            .documents(
                "SELECT '1' AS doc FROM identity_rows WHERE kind='account' LIMIT 1",
                &[],
            )
            .map_err(|_| STORAGE)?
            .is_empty())
    }
    pub fn clean(&self, now: i64) -> Result<Vec<Value>> {
        self.0.execute("DELETE FROM identity_rows WHERE rowid IN (SELECT rowid FROM identity_rows WHERE expires>0 AND expires<=? LIMIT 500)",&[&now.to_string()]).map_err(|_|STORAGE)?;
        self.0
            .documents(
                "SELECT doc FROM identity_rows WHERE kind='outbox' ORDER BY rowid LIMIT 12",
                &[],
            )
            .map_err(|_| STORAGE)?
            .iter()
            .map(|s| serde_json::from_str(s).map_err(|_| STORAGE))
            .collect()
    }
}
impl<D: Sql> Store for IdentityStore<D> {
    fn get(&self, kind: &str, key: &str) -> Result<Option<Value>> {
        self.0
            .documents(
                "SELECT doc FROM identity_rows WHERE kind=? AND key=?",
                &[kind, key],
            )
            .map_err(|_| STORAGE)?
            .pop()
            .map(|s| serde_json::from_str(&s).map_err(|_| STORAGE))
            .transpose()
    }
    fn put(&self, kind: &str, key: &str, value: &Value, expires: i64) -> Result<()> {
        self.0.execute("INSERT INTO identity_rows(kind,key,doc,expires) VALUES(?,?,?,?) ON CONFLICT(kind,key) DO UPDATE SET doc=excluded.doc,expires=excluded.expires",&[kind,key,&value.to_string(),&expires.to_string()]).map_err(|_|STORAGE)
    }
    fn remove(&self, kind: &str, key: &str) -> Result<()> {
        self.0
            .execute(
                "DELETE FROM identity_rows WHERE kind=? AND key=?",
                &[kind, key],
            )
            .map_err(|_| STORAGE)
    }
    fn sessions(&self, account: &str, now: i64) -> Result<usize> {
        self.0.documents("SELECT CAST(count(*) AS TEXT) AS doc FROM identity_rows s JOIN identity_rows a ON a.kind='account' AND a.key=json_extract(s.doc,'$.accountId') WHERE s.kind='session' AND a.key=? AND s.expires>? AND json_extract(s.doc,'$.version')=json_extract(a.doc,'$.securityVersion')",&[account,&now.to_string()]).map_err(|_|STORAGE)?.pop().and_then(|v|v.parse().ok()).ok_or(STORAGE)
    }
}
