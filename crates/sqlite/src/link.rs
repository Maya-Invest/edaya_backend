use super::{Sql, Store, encode, platform::PlatformStore};
use chrono::SecondsFormat;
use edaya_application::link::Local;
use edaya_domain::{
    invitation::Sealed,
    link::{Invite, Route},
    *,
};

fn role(kind: Kind) -> &'static str {
    match kind {
        Kind::Staff => "staff",
        Kind::Guardian => "guardian",
        Kind::Teacher => "teacher",
        Kind::Student => "student",
    }
}
fn at(t: Instant) -> String {
    t.to_rfc3339_opts(SecondsFormat::Millis, true)
}

impl<D: Sql> Local for Store<D> {
    fn invite(&self, id: &str) -> Result<Option<Invite>> {
        Ok(self
            .query("SELECT doc FROM profile_invitations WHERE id=?", &[id])?
            .pop())
    }
    fn latest(&self, kind: Kind, target: &ActorId) -> Result<Option<Invite>> {
        Ok(self.query("SELECT doc FROM profile_invitations WHERE kind=? AND target=? ORDER BY rowid DESC LIMIT 1",&[role(kind),target.as_str()])?.pop())
    }
    fn invitation_catalog(&self) -> Result<communications::Settings> {
        edaya_application::communications::Communications::templates(self)
    }
    fn invitation_language(&self, id: &str) -> Result<messaging::Language> {
        Ok(self
            .query(
                "SELECT json_quote(locale) AS doc FROM invitation_locales WHERE id=?",
                &[id],
            )?
            .pop()
            .unwrap_or_default())
    }
    fn create_invite(
        &self,
        row: &Invite,
        token: Sealed,
        contact: &str,
        language: communications::Locale,
    ) -> Result<()> {
        self.0.execute(
            "INSERT INTO profile_invitations(doc,digest,envelope,contact) VALUES(?,?,?,?)",
            &[&encode(row)?, &token.digest, &token.envelope, contact],
        )?;
        self.0.execute(
            "INSERT INTO invitation_locales(id,locale) VALUES(?,?)",
            &[&row.id, &language.choose("fr", "en")],
        )
    }
    fn update_invite(&self, row: &Invite) -> Result<()> {
        self.0.execute("UPDATE profile_invitations SET doc=?,revision=revision+1,dirty=1,envelope=NULL WHERE id=?",&[&encode(row)?,&row.id])
    }
    fn subject_bound(&self, kind: Kind, subject: &SubjectId, id: &ActorId) -> Result<bool> {
        let table = match kind {
            Kind::Guardian => "guardians",
            Kind::Teacher => "teachers",
            Kind::Staff => "staff_members",
            Kind::Student => "students",
        };
        Ok(!self
            .0
            .documents(
                &format!(
                    "SELECT id AS doc FROM {table} WHERE doc->>'$.subjectId'=? AND id<>? LIMIT 1"
                ),
                &[subject.as_str(), id.as_str()],
            )?
            .is_empty())
    }
    fn queue_membership(&self, subject: &SubjectId) -> Result<()> {
        self.0.execute(
            "INSERT OR REPLACE INTO school_changes(kind,resource,payload) VALUES('membership',?,?)",
            &[
                subject.as_str(),
                &encode(&projection::Change::Membership(subject.clone()))?,
            ],
        )
    }
    fn link_profile(&self, p: &Profile, owner: bool) -> Result<()> {
        self.0.execute(
            "DELETE FROM profiles WHERE kind=? AND actor=? AND subject<>?",
            &[role(p.kind), p.actor_id.as_str(), p.subject_id.as_str()],
        )?;
        self.0.execute(
            "INSERT OR IGNORE INTO profiles(doc) VALUES(?)",
            &[&encode(p)?],
        )?;
        if owner {
            self.0.execute("UPDATE school SET doc=json_remove(json_set(doc,'$.ownerSubjectId',?),'$.pendingOwnerStaffId') WHERE slot=1",&[p.subject_id.as_str()])?;
        }
        Ok(())
    }
    fn pending_guardians(&self, now: Instant) -> Result<Vec<Invite>> {
        self.query("SELECT doc FROM profile_invitations WHERE kind='guardian' AND status='pending' AND doc->>'$.expiresAt'>? ORDER BY rowid DESC",&[&at(now)])
    }
    fn envelope(&self, id: &str) -> Result<Option<String>> {
        Ok(self.0.documents("SELECT envelope AS doc FROM profile_invitations WHERE id=? AND envelope IS NOT NULL",&[id])?.pop())
    }
    fn elevated(&self, staff: &ActorId, now: Instant) -> Result<bool> {
        Ok(!self.0.documents("SELECT id AS doc FROM permission_assignments WHERE staff=?1 AND status='active'
            AND permission IN ('ACCESS_CONTROL_MANAGE','SCHOOL_LIFECYCLE_MANAGE')
            AND (doc->>'$.startsAt' IS NULL OR julianday(doc->>'$.startsAt')<=julianday(?2))
            AND (doc->>'$.endsAt' IS NULL OR julianday(doc->>'$.endsAt')>julianday(?2))
            UNION ALL SELECT id AS doc FROM staff_assignments WHERE staff=?1 AND EXISTS(
              SELECT 1 FROM json_each(doc,'$.permissions') WHERE value IN ('ACCESS_CONTROL_MANAGE','SCHOOL_LIFECYCLE_MANAGE')
            ) LIMIT 1",&[staff.as_str(),&at(now)])?.is_empty())
    }
}
impl<D: Sql> Store<D> {
    pub fn unpublished_invites(&self) -> Result<Vec<Route>> {
        self.query("SELECT json_object('id',id,'school',doc->>'$.schoolId','kind',kind,'digest',digest,'revision',revision,'contact',contact,
         'pending',json(CASE WHEN status='pending' THEN 'true' ELSE 'false' END),
         'queued',json(CASE WHEN status='pending' AND doc->>'$.deliveryStatus'='queued' THEN 'true' ELSE 'false' END),
         'accepted',doc->>'$.acceptedSubjectId','owner',json(CASE WHEN kind='staff' AND doc->>'$.acceptedSubjectId'=(SELECT s.doc->>'$.ownerSubjectId' FROM school s WHERE slot=1) THEN 'true' ELSE 'false' END),
         'expires',doc->>'$.expiresAt') AS doc FROM profile_invitations WHERE dirty=1 ORDER BY rowid LIMIT 50",&[])
    }
    pub fn confirm_invites(&self, routes: &[Route]) -> Result<()> {
        self.0.execute("UPDATE profile_invitations SET dirty=0 WHERE (id,revision) IN (SELECT value->>'$.id',value->>'$.revision' FROM json_each(?))",&[&encode(&routes)?])
    }
}

impl<D: Sql> PlatformStore<D> {
    pub fn publish_invites(&self, school: &SchoolId, routes: &[Route]) -> Result<()> {
        for r in routes {
            if &r.school != school {
                return Err(Error::Forbidden);
            }
            let db = &self.0.0;
            db.execute("INSERT INTO profile_routes(id,school,digest,contact,revision,kind,pending,queued,expires)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)
             ON CONFLICT(id) DO UPDATE SET revision=excluded.revision,pending=excluded.pending,queued=excluded.queued
             WHERE school=excluded.school AND digest=excluded.digest AND revision<excluded.revision",
             &[&r.id,school.as_str(),&r.digest,&r.contact,&r.revision.to_string(),role(r.kind),if r.pending{"1"}else{"0"},if r.queued{"1"}else{"0"},&at(r.expires)])?;
            if let Some(subject) = &r.accepted {
                db.execute(
                    "INSERT OR IGNORE INTO membership_index(subject,school) VALUES(?,?)",
                    &[subject.as_str(), school.as_str()],
                )?;
                if r.owner {
                    db.execute("UPDATE tenants SET doc=json_set(doc,'$.ownerSubjectId',?) WHERE id=? AND doc->>'$.ownerSubjectId' IS NULL",&[subject.as_str(),school.as_str()])?;
                }
            }
        }
        Ok(())
    }
    pub fn invite_target(&self, key: &str, digest: bool) -> Result<Option<(SchoolId, String)>> {
        let sql = if digest {
            "SELECT json_array(school,id) AS doc FROM profile_routes WHERE digest=?"
        } else {
            "SELECT json_array(school,id) AS doc FROM profile_routes WHERE id=?"
        };
        Ok(self.0.query(sql, &[key])?.pop())
    }
    pub fn invitation_schools(
        &self,
        contacts: &[String],
        id: Option<&str>,
        now: Instant,
    ) -> Result<Vec<SchoolId>> {
        self.0.query("SELECT DISTINCT json_quote(school) AS doc FROM profile_routes WHERE kind='guardian'
          AND contact IN (SELECT value FROM json_each(?1)) AND ((?2='' AND pending=1 AND expires>?3) OR id=?2) ORDER BY school",
          &[&encode(&contacts)?,id.unwrap_or_default(),&at(now)])
    }
    pub fn queued_invites(&self) -> Result<Vec<(SchoolId, String)>> {
        self.0.query("SELECT json_array(i.school,i.id) AS doc FROM profile_routes i JOIN tenants t ON t.id=i.school
         WHERE i.queued=1 AND t.active=1 ORDER BY i.rowid LIMIT 10",&[])
    }
}
