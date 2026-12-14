use super::PlatformStore;
use crate::{
    Sql,
    common::{
        encode,
        invitations::{at, role},
    },
};
use edaya_school::domain::{onboarding::link::Route, *};

impl<D: Sql> PlatformStore<D> {
    pub fn publish_invites(&self, school: &SchoolId, routes: &[Route]) -> Result<()> {
        for r in routes {
            if &r.school != school {
                return Err(Error::Forbidden);
            }
            let db = &self.0.0;
            db.execute(
                "DELETE FROM dispatch_leases WHERE kind='profile' AND id=? AND version<?",
                &[&r.id, &r.revision.to_string()],
            )?;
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
        let contacts = encode(&contacts)?;
        match id.filter(|s|!s.is_empty()){
            Some(id)=> self.0.query(
                "SELECT json_quote(school) AS doc FROM profile_routes WHERE id=? AND kind='guardian'
                 AND contact IN (SELECT value FROM json_each(?))",
                &[id,&contacts],
            ),
            None=>self.0.query(
                "SELECT DISTINCT json_quote(school) AS doc FROM profile_routes
                 WHERE contact IN (SELECT value FROM json_each(?)) AND kind='guardian'
                   AND pending=1 AND expires>? ORDER BY school",
                &[&contacts,&at(now)],
            )
        }
    }
    pub fn queued_invites(&self) -> Result<Vec<(SchoolId, String)>> {
        self.0.query("SELECT json_array(i.school,i.id) AS doc FROM profile_routes i JOIN tenants t ON t.id=i.school
         WHERE i.queued=1 AND t.active=1 ORDER BY i.rowid LIMIT 10",&[])
    }
}
