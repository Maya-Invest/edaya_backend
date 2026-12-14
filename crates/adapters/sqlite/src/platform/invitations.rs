use crate::{
    Sql,
    common::{digest, encode},
    platform::PlatformStore,
};
use chrono::SecondsFormat;
use edaya_platform::domain::{
    Error, Instant, Result, SchoolId, onboarding::invitation::*, support::Filter,
};
use edaya_platform::ports::onboarding::{Caller, InvitationStore, Queued};

impl<D: Sql> InvitationStore for PlatformStore<D> {
    fn invitation_id(&self) -> String {
        uuid::Uuid::new_v4().to_string()
    }
    fn invitations(&self, c: &Caller, q: &Filter) -> Result<Vec<Invitation>> {
        let search = q.search.as_deref().unwrap_or_default();
        let limit = q.limit.unwrap_or(25).to_string();
        let offset = q.offset.to_string();
        match &c.school {
            Some(id) => self.0.query(
                "SELECT doc FROM administrative_invitations WHERE kind=? AND school=?
                 AND instr(search,?)>0 ORDER BY created DESC,id LIMIT ? OFFSET ?",
                &[c.kind.kind(), id.as_str(), search, &limit, &offset],
            ),
            None => self.0.query(
                "SELECT doc FROM administrative_invitations WHERE kind=? AND instr(search,?)>0
                 ORDER BY created DESC,id LIMIT ? OFFSET ?",
                &[c.kind.kind(), search, &limit, &offset],
            ),
        }
    }
    fn invitation(&self, id: &str, kind: Purpose) -> Result<Option<Invitation>> {
        Ok(self
            .0
            .query(
                "SELECT doc FROM administrative_invitations WHERE id=? AND kind=?",
                &[id, kind.kind()],
            )?
            .pop())
    }
    fn replay_invitation(&self, c: &Caller, input: &Command) -> Result<Option<Invitation>> {
        let (action, key) = input.identity(c.kind);
        let row:Option<(String,Invitation)>=self.0.query("SELECT json_array(digest,json(result)) AS doc FROM administration_changes WHERE subject=? AND command=? AND request_id=?",&[c.subject.as_str(),&action,key])?.pop();
        let Some((expected, prior)) = row else {
            return Ok(None);
        };
        if expected != digest(&(c.kind, &c.school, input))? {
            return Err(Error::Conflict(
                "COMMAND_REPLAY_CONFLICT",
                "Request identity was already used with different input".into(),
            ));
        }
        Ok(Some(prior))
    }
    fn write_invitation(
        &self,
        c: &Caller,
        input: &Command,
        row: &Invitation,
        sealed: Option<Sealed>,
        now: Instant,
    ) -> Result<()> {
        let (action, key) = input.identity(c.kind);
        let school = c.school.as_ref().map_or("", SchoolId::as_str);
        let db = &self.0.0;
        let id = &row.id;
        if !db
            .documents(
                "SELECT school AS doc FROM school_reservations WHERE invitation=?",
                &[id],
            )?
            .is_empty()
        {
            return Err(Error::Conflict(
                "COMMAND_REPLAY_CONFLICT",
                "School creation is in progress".into(),
            ));
        }
        let (resource, target) = if c.kind == Purpose::OwnershipTransfer
            && matches!(input, Command::Issue(_))
        {
            db.execute("UPDATE administrative_mail SET status='completed' WHERE status='pending' AND invitation_id IN
            (SELECT id FROM administrative_invitations WHERE kind='ownership-transfer' AND school=? AND doc->>'$.status'='pending')",&[school])?;
            db.execute("UPDATE administrative_invitations SET envelope=NULL,
            doc=json_set(doc,'$.status','revoked','$.delivery','superseded','$.revision',(doc->>'$.revision')+1)
            WHERE kind='ownership-transfer' AND school=? AND doc->>'$.status'='pending'",&[school])?;
            ("ownership", school)
        } else {
            (c.kind.kind(), id.as_str())
        };
        let doc = encode(row)?;
        db.execute("UPDATE administrative_mail SET status='completed' WHERE invitation_id=? AND status='pending'",&[id])?;
        if let Some(token) = sealed {
            let search = format!("{} {} {}", id, row.email, school).to_lowercase();
            db.execute("INSERT INTO administrative_invitations(id,kind,school,doc,digest,envelope,search)
             VALUES(?,?,nullif(?,''),?,?,?,?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc,digest=excluded.digest,envelope=excluded.envelope",
            &[id,c.kind.kind(),school,&doc,&token.digest,&token.envelope,&search])?;
            db.execute("INSERT INTO administrative_mail(id,invitation_id,version,status) VALUES(?,?,?,'pending')",&[&self.invitation_id(),id,&row.delivery_version.to_string()])?;
        } else {
            db.execute(
                "UPDATE administrative_invitations SET doc=?,envelope=NULL WHERE id=?",
                &[&doc, id],
            )?;
        }
        if c.kind == Purpose::CreationInvitation {
            db.execute("INSERT INTO invitation_cohort(id,created_at,status,school) VALUES(?1,?2->>'$.createdAt',?2->>'$.status',?2->>'$.schoolId')
                ON CONFLICT(id) DO UPDATE SET status=excluded.status,school=excluded.school",&[id,&doc])?;
        }
        let at = now.to_rfc3339_opts(SecondsFormat::Millis, true);
        db.execute("INSERT INTO administration_changes(subject,actor,command,request_id,digest,result,resource,reason,recorded_at)
            VALUES(?,?,?,?,?,?,?,'',?)",&[c.subject.as_str(),c.actor.as_str(),&action,key,&digest(&(c.kind,&c.school,input))?,&doc,target,&at])?;
        db.execute("INSERT INTO platform_audit(id,actor,school,action,resource_type,resource_id,outcome,created_at)
            VALUES(?,?,nullif(?,''),?,?,?,'succeeded',?)",&[&self.invitation_id(),c.subject.as_str(),school,&action,resource,target,&at])
    }
    fn pending(&self, creation: bool, now: Instant, key: Option<&str>) -> Result<Option<Queued>> {
        let at = now.to_rfc3339_opts(SecondsFormat::Millis, true);
        let row:Option<(String,Invitation,String,Purpose)>=self.0.query("SELECT json_array(j.id,json(i.doc),i.envelope,i.kind) AS doc
          FROM administrative_mail j JOIN administrative_invitations i ON i.id=j.invitation_id
          LEFT JOIN tenants t ON t.id=i.school WHERE j.status='pending' AND j.version=i.doc->>'$.deliveryVersion'
          AND i.doc->>'$.status'='pending' AND i.doc->>'$.delivery'='pending' AND i.doc->>'$.expiresAt'>?
          AND i.envelope IS NOT NULL AND ((i.kind='creation-invitation' AND ?='1') OR (i.kind='ownership-transfer' AND t.active=1))
          AND (?3='' OR j.id=?3)
          ORDER BY j.rowid LIMIT 1",&[&at,if creation{"1"}else{"0"},key.unwrap_or_default()])?.pop();
        Ok(row.map(|(key, row, envelope, kind)| Queued {
            key,
            row,
            envelope,
            kind,
        }))
    }
    fn claim(&self, key: &str, row: &Invitation) -> Result<()> {
        self.0.0.execute(
            "DELETE FROM dispatch_leases WHERE kind='admin' AND id=?",
            &[key],
        )?;
        self.0.0.execute("UPDATE administrative_mail SET status='claimed',failure='DELIVERY_UNCERTAIN' WHERE id=?",&[key])?;
        self.0.0.execute(
            "UPDATE administrative_invitations SET doc=? WHERE id=?",
            &[&encode(row)?, &row.id],
        )
    }
    fn claimed(&self, r: &Receipt) -> Result<Option<Invitation>> {
        Ok(self.0.query("SELECT i.doc AS doc FROM administrative_invitations i JOIN administrative_mail j ON i.id=j.invitation_id
            WHERE j.id=? AND j.invitation_id=? AND j.version=? AND j.status='claimed'",&[&r.key,&r.id,&r.version.to_string()])?.pop())
    }
    fn complete(&self, r: &Receipt, row: &Invitation) -> Result<()> {
        let status = if row.delivery == Delivery::Uncertain {
            "uncertain"
        } else {
            "completed"
        };
        self.0.0.execute(
            "UPDATE administrative_mail SET status=?,failure=nullif(?,'') WHERE id=?",
            &[
                status,
                row.delivery_failure.as_deref().unwrap_or_default(),
                &r.key,
            ],
        )?;
        self.0.0.execute(
            "UPDATE administrative_invitations SET doc=?,envelope=NULL WHERE id=?",
            &[&encode(row)?, &r.id],
        )
    }
}
