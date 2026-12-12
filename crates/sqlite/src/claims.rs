use super::{Sql, Store, digest, encode, platform::PlatformStore};
use chrono::SecondsFormat;
use edaya_application::claims::{Claims, Ownership};
use edaya_domain::{
    catalog::StaffMember,
    claims::{Acceptance, Decision, Transfer},
    invitation::Invitation,
    *,
};

fn action(row: &Invitation) -> &'static str {
    if row.outgoing_owner.is_some() {
        "school.ownership-transfer.accept"
    } else {
        "school.creation-invitation.accept"
    }
}
fn replay() -> Error {
    Error::Conflict(
        "COMMAND_REPLAY_CONFLICT",
        "Request identity was already used with different input".into(),
    )
}
impl<D: Sql> Claims for PlatformStore<D> {
    fn by_digest(&self, key: &str) -> Result<Option<Invitation>> {
        Ok(self
            .0
            .query(
                "SELECT doc FROM administrative_invitations WHERE digest=?",
                &[key],
            )?
            .pop())
    }
    fn accepted(&self, c: &Acceptance) -> Result<bool> {
        let saved=self.0.0.documents("SELECT digest AS doc FROM administration_changes WHERE subject=? AND command IN ('school.creation-invitation.accept','school.ownership-transfer.accept') AND request_id=?",&[c.subject_id.as_str(),&c.request_id])?;
        let Some(first) = saved.first() else {
            return Ok(false);
        };
        if first != &digest(c)? {
            return Err(replay());
        }
        Ok(true)
    }
    fn outstanding(&self, school: Option<&SchoolId>) -> Result<Option<Transfer>> {
        Ok(self.0.query("SELECT plan AS doc FROM ownership_transfers WHERE ?1='' OR school=?1 ORDER BY rowid LIMIT 1",&[school.map_or("",SchoolId::as_str)])?.pop())
    }
    fn reserve(&self, t: &Transfer) -> Result<()> {
        self.0.0.execute(
            "INSERT INTO ownership_transfers(school,plan) VALUES(?,?)",
            &[t.school.as_str(), &encode(t)?],
        )
    }
    fn cancel(&self, t: &Transfer) -> Result<()> {
        self.0.0.execute(
            "DELETE FROM ownership_transfers WHERE school=?",
            &[t.school.as_str()],
        )
    }
    fn record(&self, c: &Acceptance, row: &Invitation, now: Instant) -> Result<()> {
        let doc = encode(row)?;
        let at = now.to_rfc3339_opts(SecondsFormat::Millis, true);
        let db = &self.0.0;
        let subject = c.subject_id.as_str();
        let school = row.school_id.as_ref().map_or("", SchoolId::as_str);
        db.execute("UPDATE administrative_invitations SET doc=?,envelope=CASE WHEN ?='' THEN envelope ELSE NULL END WHERE id=?",&[&doc,school,&row.id])?;
        let kind = if row.outgoing_owner.is_some() {
            db.execute("UPDATE tenants SET doc=json_set(doc,'$.ownerSubjectId',?,'$.onboardingCompleted',json('false'),'$.onboardingStep',0)
            WHERE id=?",&[subject,school])?;
            db.execute("UPDATE support_grants SET revoked_at=?,doc=json_set(doc,'$.status','revoked','$.revision',(doc->>'$.revision')+1)
            WHERE school_id=? AND revoked_at IS NULL",&[&at,school])?;
            db.execute(
                "INSERT OR IGNORE INTO membership_index(subject,school) VALUES(?,?)",
                &[subject, school],
            )?;
            db.execute("UPDATE administrative_mail SET status='completed' WHERE invitation_id=? AND status='pending'",&[&row.id])?;
            "ownership-transfer"
        } else {
            "creation-invitation"
        };
        db.execute("INSERT INTO administration_changes(subject,actor,command,request_id,digest,result,resource,reason,recorded_at)
            VALUES(?1,?1,?2,?3,?4,?5,?6,'',?7)",&[subject,action(row),&c.request_id,&digest(c)?,&doc,&row.id,&at])?;
        db.execute("INSERT INTO platform_audit(id,actor,school,action,resource_type,resource_id,outcome,created_at)
            VALUES(?,?,nullif(?,''),?,?,?,'succeeded',?)",&[&uuid::Uuid::new_v4().to_string(),subject,school,action(row),kind,&row.id,&at])
    }
}
impl<D: Sql> Ownership for Store<D> {
    fn ownership_receipt(&self, t: &Transfer) -> Result<Option<Decision>> {
        let existing:Option<(String,Decision)>=self.query("SELECT json_array(digest,json(decision)) AS doc FROM ownership_receipts WHERE subject=? AND request_id=?",&[t.command.subject_id.as_str(),&t.command.request_id])?.pop();
        let Some((hash, result)) = existing else {
            return Ok(None);
        };
        if hash != digest(&t.command)? {
            return Ok(Some(Decision::Unavailable));
        }
        Ok(Some(result))
    }
    fn store_receipt(&self, t: &Transfer, result: Decision) -> Result<()> {
        self.0.execute(
            "INSERT INTO ownership_receipts VALUES(?,?,?,?)",
            &[
                &t.command.request_id,
                t.command.subject_id.as_str(),
                &digest(&t.command)?,
                &encode(&result)?,
            ],
        )
    }
    fn save_owner(&self, school: &School, member: &StaffMember) -> Result<()> {
        let profile = Profile {
            kind: Kind::Staff,
            actor_id: member.id.clone(),
            school_id: school.id.clone(),
            subject_id: member.subject_id.clone().ok_or(Error::Storage)?,
            grants: vec![],
        };
        self.0.execute(
            "INSERT OR IGNORE INTO profiles(doc) VALUES(?)",
            &[&encode(&profile)?],
        )?;
        self.0
            .execute("UPDATE school SET doc=? WHERE slot=1", &[&encode(school)?])
    }
    fn actor_id(&self) -> Result<ActorId> {
        ActorId::new(&uuid::Uuid::new_v4().to_string())
    }
}
