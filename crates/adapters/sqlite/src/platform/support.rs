use crate::{
    Sql, Store,
    common::{digest, encode},
    platform::PlatformStore,
};
use chrono::SecondsFormat;
use edaya_platform::domain::{ActorId, Error, Instant, Result, SchoolId, SubjectId, support::*};
use edaya_platform::ports::Cases;

impl<D: Sql> Store<D> {
    fn support_rows<T: serde::de::DeserializeOwned>(
        &self,
        school: Option<&SchoolId>,
        q: &Filter,
        table: &str,
    ) -> Result<Vec<T>> {
        let unresolved = if q.unresolved == Some(true) {
            " AND status NOT IN ('resolved','closed')"
        } else {
            ""
        };
        let mut sql = format!("SELECT doc FROM {table} WHERE doc IS NOT NULL{unresolved}");
        let mut args = Vec::new();
        if let Some(id) = school {
            sql.push_str(" AND school_id=?");
            args.push(id.as_str());
        }
        if let Some(search) = q.search.as_deref().filter(|s| !s.is_empty()) {
            sql.push_str(" AND instr(search,?)>0");
            args.push(search);
        }
        let limit = q.limit.unwrap_or(25).to_string();
        let offset = q.offset.to_string();
        sql.push_str(" ORDER BY created_at DESC,id LIMIT ? OFFSET ?");
        args.extend([limit.as_str(), offset.as_str()]);
        self.query(&sql, &args)
    }
}

impl<D: Sql> Cases for PlatformStore<D> {
    fn ticket(&self, id: &str) -> Result<Option<Case>> {
        Ok(self
            .0
            .query(
                "SELECT doc FROM support_cases WHERE id=? AND doc IS NOT NULL",
                &[id],
            )?
            .pop())
    }
    fn grant(&self, id: &str) -> Result<Option<AccessGrant>> {
        Ok(self
            .0
            .query(
                "SELECT doc FROM support_grants WHERE id=? AND doc IS NOT NULL",
                &[id],
            )?
            .pop())
    }
    fn tickets(&self, school: Option<&SchoolId>, q: &Filter) -> Result<Vec<Case>> {
        self.0.support_rows(school, q, "support_cases")
    }
    fn grants(&self, school: Option<&SchoolId>, q: &Filter) -> Result<Vec<AccessGrant>> {
        if q.unresolved.is_some() {
            return Err(Error::Invalid("Invalid grant query"));
        }
        self.0.support_rows(school, q, "support_grants")
    }
    fn support_id(&self) -> String {
        uuid::Uuid::new_v4().to_string()
    }
    fn support_replay(&self, subject: &SubjectId, input: &Command) -> Result<Option<Change>> {
        let (action, key, _) = input.identity();
        let saved:Option<(String,String)>=self.0.query("SELECT json_array(digest,result) AS doc FROM administration_changes WHERE subject=? AND command=? AND request_id=?",
           &[subject.as_str(),action,key])?.pop();
        let Some((hash, out)) = saved else {
            return Ok(None);
        };
        if hash != digest(input)? {
            return Err(Error::Conflict(
                "COMMAND_REPLAY_CONFLICT",
                "Request identity was already used with different input".into(),
            ));
        }
        if matches!(input, Command::Read(_)) {
            return Err(Error::Conflict(
                "SUPPORT_READ_REQUIRES_NEW_REQUEST",
                "Read again with a new request identifier".into(),
            ));
        }
        serde_json::from_str(&out)
            .map(Some)
            .map_err(|_| Error::Storage)
    }
    fn save_support(
        &self,
        subject: &SubjectId,
        actor: &ActorId,
        cmd: &Command,
        result: &Change,
        now: Instant,
    ) -> Result<()> {
        let (action, key, resource) = cmd.identity();
        let (id, school) = result.target();
        let at = now.to_rfc3339_opts(SecondsFormat::Millis, true);
        let school = school.as_str();
        let db = &self.0.0;
        match result {
            Change::Case(c) => {
                let doc = encode(c)?;
                db.execute(
                    "INSERT INTO support_cases(id,status,school_id,doc,search,created_at)
                   VALUES(?1,?2->>'$.status',?3,?2,?4,?2->>'$.createdAt')
                   ON CONFLICT(id) DO UPDATE SET status=excluded.status,doc=excluded.doc",
                    &[
                        id,
                        &doc,
                        school,
                        &format!("{} {} {}", id, c.subject, school).to_lowercase(),
                    ],
                )?;
                if matches!(cmd, Command::Update(_)) && c.status.done() {
                    db.execute("UPDATE support_grants SET revoked_at=?,doc=json_set(doc,'$.status','revoked','$.revision',(doc->>'$.revision')+1)
                        WHERE case_id=? AND revoked_at IS NULL",&[&at,id])?;
                }
            }
            Change::Grant(g) => {
                let doc = encode(g)?;
                db.execute("INSERT INTO support_grants(id,operator_id,school_id,revoked_at,doc,case_id,created_at,search)
                   VALUES(?1,?2,?3,nullif(?4,''),?5,?6,?5->>'$.createdAt',?7)
                   ON CONFLICT(id) DO UPDATE SET doc=excluded.doc,revoked_at=excluded.revoked_at",
                   &[id,g.operator_id.as_str(),school,if g.status==GrantState::Revoked{&at}else{""},&doc,&g.case_id,&format!("{id} {school}").to_lowercase()])?;
            }
            Change::Read(..) => (),
        }
        let saved = if matches!(result, Change::Read(..)) {
            encode(&id)?
        } else {
            encode(result)?
        };
        db.execute("INSERT INTO administration_changes(subject,actor,command,request_id,digest,result,resource,reason,recorded_at)
          VALUES(?,?,?,?,?,?,?,'',?)",&[subject.as_str(),actor.as_str(),action,key,&digest(cmd)?,&saved,id,&at])?;
        db.execute("INSERT INTO platform_audit(id,actor,school,action,resource_type,resource_id,outcome,created_at)
          VALUES(?,?,?,?,?,?,'succeeded',?)",&[&self.support_id(),subject.as_str(),school,action,resource,id,&at])
    }
}
