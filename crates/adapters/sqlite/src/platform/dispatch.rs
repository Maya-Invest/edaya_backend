use crate::{
    Sql,
    common::invitations::at,
    dispatch::{Invitation, PAGE, Publication, begin, publication},
    platform::PlatformStore,
};
use edaya_platform::ports::Policies;
use edaya_school::domain::{Instant, Result, SchoolId};

impl<D: Sql> PlatformStore<D> {
    pub fn publish_invitations(&self, now: Instant) -> Result<Publication> {
        let db = &self.0.0;
        let (expires, capacity) = begin(db, now)?;
        if capacity == 0 {
            return publication(db, vec![], None, now);
        }
        let settings = self.settings()?.settings;
        if !settings.account_invitations_enabled {
            return publication(db, vec![], None, now);
        }
        let mut tickets = db.documents(
            "INSERT OR REPLACE INTO dispatch_leases(kind,id,version,expires)
             SELECT 'admin',j.id,j.version,?1 FROM administrative_mail j
             JOIN administrative_invitations i ON i.id=j.invitation_id
             LEFT JOIN tenants t ON t.id=i.school
             WHERE j.status='pending' AND j.version=i.doc->>'$.deliveryVersion'
             AND i.doc->>'$.status'='pending' AND i.doc->>'$.delivery'='pending' AND i.doc->>'$.expiresAt'>?2
             AND i.envelope IS NOT NULL AND ((i.kind='creation-invitation' AND ?3='1') OR (i.kind='ownership-transfer' AND t.active=1))
             AND NOT EXISTS(SELECT 1 FROM dispatch_leases l WHERE l.kind='admin' AND l.id=j.id)
             ORDER BY j.rowid LIMIT ?4 RETURNING ticket AS doc",
             &[&expires,&at(now),if settings.creation_invitations_enabled {"1"} else {"0"},&PAGE.min(capacity).to_string()])?;
        tickets.extend(db.documents(
            "INSERT OR REPLACE INTO dispatch_leases(kind,id,version,expires)
             SELECT 'profile',p.id,p.revision,?1 FROM profile_routes p JOIN tenants t ON t.id=p.school
             WHERE p.queued=1 AND p.pending=1 AND p.expires>?3 AND t.active=1
             AND NOT EXISTS(SELECT 1 FROM dispatch_leases l WHERE l.kind='profile' AND l.id=p.id AND l.version=p.revision)
             ORDER BY p.school,p.rowid LIMIT ?2 RETURNING ticket AS doc",
             &[&expires,&PAGE.min(capacity-tickets.len()).to_string(),&at(now)])?);
        publication(db, tickets, None, now)
    }

    pub fn invitation_ticket(&self, ticket: &str) -> Result<Option<Invitation>> {
        if !self.settings()?.settings.account_invitations_enabled {
            return Ok(None);
        }
        let row: Option<(String, Option<SchoolId>)> = self
            .0
            .query(
                "SELECT json_array(l.id,p.school) AS doc FROM dispatch_leases l
             LEFT JOIN profile_routes p ON l.kind='profile' AND p.id=l.id AND p.revision=l.version
             LEFT JOIN tenants t ON t.id=p.school
             WHERE l.ticket=? AND (l.kind='admin' OR (p.queued=1 AND t.active=1))",
                &[ticket],
            )?
            .pop();
        Ok(row.map(|(id, school)| match school {
            Some(school) => Invitation::Profile(school, id),
            None => Invitation::Administration(id),
        }))
    }
}

impl<D: Sql> PlatformStore<D> {
    /// Space starts across consumer isolates. Workers wait outside the object.
    pub fn provider_slot(&self, provider: &str, now: Instant, per_second: u32) -> Result<u64> {
        if !(1..=1000).contains(&per_second) {
            return Err(edaya_school::domain::Error::Invalid(
                "Invalid dispatch rate",
            ));
        }
        let spacing = 1000_u32.div_ceil(per_second);
        let time = now.timestamp_millis().to_string();
        self.0
            .query(
                "INSERT INTO provider_slots(provider,next_ms) VALUES(?1,?2+?3)
          ON CONFLICT(provider) DO UPDATE SET next_ms=max(next_ms,CAST(?2 AS INTEGER))+?3
          RETURNING CAST(next_ms-?3-?2 AS TEXT) AS doc",
                &[provider, &time, &spacing.to_string()],
            )?
            .pop()
            .ok_or(edaya_school::domain::Error::Storage)
    }
}
