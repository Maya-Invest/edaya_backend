use crate::{
    Sql, Store,
    common::{
        encode,
        invitations::{at, role},
    },
};
use edaya_kernel::projections as projection;
use edaya_school::domain::notifications::messaging;
use edaya_school::domain::{
    onboarding::{
        Sealed,
        link::{Invite, Route},
    },
    *,
};
use edaya_school::ports::onboarding::Local;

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
        edaya_school::ports::communications::Communications::templates(self)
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
