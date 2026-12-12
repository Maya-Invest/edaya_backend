use super::{Sql, Store, digest, encode, platform::PlatformStore};
use chrono::SecondsFormat;
use edaya_application::accounts::Ledger;
use edaya_domain::{accounts::*, *};

impl<D: Sql> Store<D> {
    pub fn linked_account(&self, id: &SubjectId) -> Result<bool> {
        Ok(!self.0.documents("SELECT 'yes' AS doc WHERE EXISTS(SELECT 1 FROM staff_members WHERE doc->>'$.subjectId'=?1)
           OR EXISTS(SELECT 1 FROM teachers WHERE doc->>'$.subjectId'=?1)
           OR EXISTS(SELECT 1 FROM guardians WHERE doc->>'$.subjectId'=?1)
           OR EXISTS(SELECT 1 FROM students WHERE doc->>'$.subjectId'=?1)",&[id.as_str()])?.is_empty())
    }
}
impl<D: Sql> Ledger for PlatformStore<D> {
    fn owns_school(&self, subject: &SubjectId) -> Result<bool> {
        Ok(!self.0.0.documents("SELECT 'yes' AS doc FROM tenants WHERE json_extract(doc,'$.ownerSubjectId')=? LIMIT 1",&[subject.as_str()])?.is_empty())
    }
    fn new_operator_id(&self) -> Result<ActorId> {
        ActorId::new(&uuid::Uuid::new_v4().to_string())
    }
    fn previous_operator(
        &self,
        actor: &SubjectId,
        q: &CreateOperator,
    ) -> Result<Option<platform::Operator>> {
        let stored:Option<(String,platform::Operator)>=self.0.query("SELECT json_array(digest,json(result)) AS doc FROM administration_changes WHERE subject=? AND command='platform.operator.create' AND request_id=?",&[actor.as_str(),&q.request_id])?.pop();
        match stored {
            None => Ok(None),
            Some((hash, _)) if hash != digest(q)? => Err(Error::Conflict(
                "COMMAND_REPLAY_CONFLICT",
                "Request identity was already used with different input".into(),
            )),
            Some((_, row)) => Ok(Some(row)),
        }
    }
    fn create_operator(
        &self,
        actor: &platform::Operator,
        q: &CreateOperator,
        row: &platform::Operator,
    ) -> Result<()> {
        let time = row.created_at.to_rfc3339_opts(SecondsFormat::Millis, true);
        let doc = encode(row)?;
        self.0
            .0
            .execute("INSERT INTO operators(doc) VALUES(?)", &[&doc])?;
        self.0.0.execute("INSERT INTO administration_changes(subject,actor,command,request_id,digest,result,resource,reason,recorded_at)
            VALUES(?,?,'platform.operator.create',?,?,?,?,'',?)",&[actor.subject_id.as_str(),actor.id.as_str(),&q.request_id,&digest(q)?,&doc,row.subject_id.as_str(),&time])?;
        self.0.0.execute("INSERT INTO platform_audit(id,actor,action,resource_type,resource_id,outcome,created_at)
            VALUES(?,?,'platform.operator.create','operator',?,'succeeded',?)",&[&uuid::Uuid::new_v4().to_string(),actor.subject_id.as_str(),row.subject_id.as_str(),&time])
    }
    fn prior_lookup(
        &self,
        subject: &SubjectId,
        q: &Inspect,
    ) -> Result<Option<Option<Diagnostics>>> {
        let row:Option<(String,Option<Diagnostics>)>=self.0.query("SELECT json_array(digest,json(result)) AS doc FROM administration_changes WHERE command='platform.account.inspect' AND subject=? AND request_id=?",&[subject.as_str(),&q.request_id])?.pop();
        match row {
            None => Ok(None),
            Some((hash, _)) if hash != digest(q)? => Err(Error::Conflict(
                "COMMAND_REPLAY_CONFLICT",
                "Request identity was already used with different input".into(),
            )),
            Some((_, data)) => Ok(Some(data)),
        }
    }
    fn finish_lookup(
        &self,
        subject: &SubjectId,
        q: &Inspect,
        result: &Option<Diagnostics>,
        at: Instant,
    ) -> Result<()> {
        let time = at.to_rfc3339_opts(SecondsFormat::Millis, true);
        self.0.0.execute("INSERT INTO administration_changes(subject,actor,command,request_id,digest,result,resource,reason,recorded_at)
          SELECT ?,id,'platform.account.inspect',?,?,?,?,'',? FROM operators WHERE subject=?",&[subject.as_str(),&q.request_id,&digest(q)?,&encode(result)?,&q.request_id,&time,subject.as_str()])?;
        self.0.0.execute("INSERT INTO platform_audit(id,actor,action,resource_type,resource_id,outcome,created_at)
            VALUES(?,?,'platform.account.inspect','account-inspection',?,'succeeded',?)",
            &[&uuid::Uuid::new_v4().to_string(),subject.as_str(),&q.request_id,&time])
    }
    fn project_revocation(&self, e: &Event) -> Result<()> {
        self.0.0.execute("INSERT INTO platform_audit(id,actor,action,resource_type,resource_id,reason,outcome,created_at)
            VALUES(?,?,'platform.account.sessions-revoked','account',?,?,'succeeded',?) ON CONFLICT(id) DO NOTHING",
            &[&e.id,e.actor_id.as_str(),e.resource_id.as_str(),&e.reason,&e.created_at.to_rfc3339_opts(SecondsFormat::Millis,true)])
    }
}
