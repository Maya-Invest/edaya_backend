use crate::{
    Sql,
    common::{digest, encode},
    platform::PlatformStore,
};
use chrono::SecondsFormat;
use edaya_platform::domain::{integrations::*, *};
use edaya_platform::ports::Integrations;

impl<D: Sql> Integrations for PlatformStore<D> {
    fn integrations(&self, q: &JobsFilter) -> Result<Vec<Client>> {
        let limit = q.limit.unwrap_or(25).to_string();
        let offset = q.offset.to_string();
        match &q.school_id {
            Some(id)=>self.0.query(
                "SELECT doc FROM integrations WHERE school=? ORDER BY created DESC,id LIMIT ? OFFSET ?",
                &[id.as_str(),&limit,&offset],
            ),
            None=>self.0.query(
                "SELECT doc FROM integrations ORDER BY created DESC,id LIMIT ? OFFSET ?",
                &[&limit,&offset],
            ),
        }
    }
    fn integration(&self, id: &str) -> Result<Option<Client>> {
        Ok(self
            .0
            .query("SELECT doc FROM integrations WHERE id=?", &[id])?
            .pop())
    }
    fn used(&self, school: &SchoolId, name: &str, at: Instant) -> Result<bool> {
        Ok(!self.0.0.documents("SELECT id AS doc FROM integrations WHERE school=? AND client=? AND doc->>'$.revokedAt' IS NULL
          AND (doc->>'$.expiresAt' IS NULL OR julianday(doc->>'$.expiresAt')>julianday(?)) LIMIT 1",
          &[school.as_str(),name,&at.to_rfc3339()])?.is_empty())
    }
    fn new_integration_id(&self) -> String {
        uuid::Uuid::new_v4().to_string()
    }
    fn replay_integration(&self, admin: &Operator, q: &Command) -> Result<Option<Client>> {
        let row:Option<(String,String)>=self.0.query("SELECT json_array(digest,result) AS doc FROM administration_changes WHERE command=? AND subject=? AND request_id=?",
           &[q.action(),admin.subject_id.as_str(),q.request()])?.pop();
        let Some((hash, saved)) = row else {
            return Ok(None);
        };
        if hash != digest(q)? {
            return Err(Error::Conflict(
                "COMMAND_REPLAY_CONFLICT",
                "Request identity was already used with different input".into(),
            ));
        }
        if q.secret() {
            return Err(Error::Conflict(
                "SECRET_ALREADY_DISPLAYED",
                "The key was already returned. Rotate it if it was not retained.".into(),
            ));
        }
        serde_json::from_str(&saved)
            .map(Some)
            .map_err(|_| Error::Storage)
    }
    fn record_integration(
        &self,
        admin: &Operator,
        q: &Command,
        row: &Client,
        key_digest: Option<&str>,
        now: Instant,
    ) -> Result<()> {
        let at = now.to_rfc3339_opts(SecondsFormat::Millis, true);
        let doc = encode(row)?;
        match q {
            Command::Create(_) => self.0.0.execute(
                "INSERT INTO integrations(doc,key_hash) VALUES(?,?)",
                &[&doc, key_digest.ok_or(Error::Storage)?],
            )?,
            _ => self.0.0.execute(
                "UPDATE integrations SET doc=?,key_hash=coalesce(nullif(?,''),key_hash) WHERE id=?",
                &[&doc, key_digest.unwrap_or_default(), &row.id],
            )?,
        }
        let result = if q.secret() {
            encode(&serde_json::json!({"id":row.id}))?
        } else {
            doc
        };
        let reason = q.reason().unwrap_or_default();
        self.0.0.execute("INSERT INTO administration_changes(subject,actor,command,request_id,digest,result,resource,reason,recorded_at)
            VALUES(?,?,?,?,?,?,?,?,?)",&[admin.subject_id.as_str(),admin.id.as_str(),q.action(),q.request(),&digest(q)?,&result,&row.id,reason,&at])?;
        self.0.0.execute("INSERT INTO platform_audit(id,actor,school,action,resource_type,resource_id,reason,outcome,created_at)
            VALUES(?,?,?,?,'integration',?,nullif(?,''),'succeeded',?)",
            &[&uuid::Uuid::new_v4().to_string(),admin.subject_id.as_str(),row.school_id.as_str(),q.action(),&row.id,reason,&at])
    }
}
