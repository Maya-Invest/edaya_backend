use super::{Sql, Store, encode, platform::PlatformStore};
use chrono::NaiveDate;
use edaya_application::{delivery::InspectionStore, projection::*};
use edaya_domain::{
    delivery::{Confirmation, Delivery},
    projection::*,
    *,
};
use uuid::Uuid;

impl<D: Sql> Store<D> {
    pub(super) fn delivery_changed(&self, id: &str) -> Result<()> {
        self.0.execute(
            "INSERT OR REPLACE INTO school_changes(kind,resource) VALUES('delivery',?)",
            &[id],
        )
    }
    pub(super) fn track_failure(
        &self,
        source: Source,
        failure: Option<&str>,
        attempts: u32,
    ) -> Result<()> {
        let key = encode(&source)?;
        let current = self
            .0
            .documents(
                "SELECT id AS doc FROM school_failures WHERE source=?",
                &[&key],
            )?
            .pop();
        match (failure, current) {
            (Some(code), None) => {
                let id = Uuid::new_v4().to_string();
                let fault = Fault {
                    id: id.clone(),
                    kind: source.kind().into(),
                    failure_code: code.into(),
                    attempts,
                };
                self.0.execute(
                    "INSERT INTO school_failures(id,source) VALUES(?,?)",
                    &[&id, &key],
                )?;
                self.0.execute(
                    "INSERT INTO school_changes(kind,resource,payload) VALUES('fault',?,?)",
                    &[&id, &encode(&Change::Failed(fault))?],
                )
            }
            (None, Some(id)) => self.resolved(&id),
            _ => Ok(()),
        }
    }
}
impl<D: Sql> SchoolChanges for Store<D> {
    fn seen(&self, at: Instant) -> Result<bool> {
        let date = at.date_naive();
        let day = date.to_string();
        if self
            .0
            .documents(
                "INSERT OR IGNORE INTO school_activity(day) VALUES(?) RETURNING day AS doc",
                &[&day],
            )?
            .is_empty()
        {
            return Ok(false);
        }
        self.0.execute(
            "INSERT INTO school_changes(kind,resource,payload) VALUES('usage',?,?)",
            &[&day, &encode(&Change::Usage(date))?],
        )?;
        Ok(true)
    }
    fn changes(&self, school: &SchoolId) -> Result<Option<Batch>> {
        let mut through = 0;
        let mut changes = vec![];
        for (seq,key,payload) in self.query::<(u64,String,Option<Change>)>(
            "SELECT json_array(serial,resource,json(payload)) AS doc FROM school_changes ORDER BY serial LIMIT 16",&[])?{
            through=seq;
            let event=match payload{
                Some(v)=>v,
                None=>Change::Delivery(Box::new(self.delivery(&key)?.ok_or(Error::Storage)?)),
            };
            changes.push(event);
        }
        Ok((through > 0).then(|| Batch {
            school: school.clone(),
            through,
            changes,
        }))
    }
    fn acknowledge(&self, through: u64) -> Result<()> {
        self.0.execute(
            "DELETE FROM school_changes WHERE serial<=CAST(? AS INTEGER)",
            &[&through.to_string()],
        )
    }
    fn operation(&self, id: &str) -> Result<Option<Source>> {
        Ok(self
            .query(
                "SELECT source AS doc FROM school_failures WHERE id=?",
                &[id],
            )?
            .pop())
    }
    fn resolved(&self, id: &str) -> Result<()> {
        if !self
            .0
            .documents(
                "DELETE FROM school_failures WHERE id=? RETURNING id AS doc",
                &[id],
            )?
            .is_empty()
        {
            self.0.execute(
                "INSERT OR REPLACE INTO school_changes(kind,resource,payload) VALUES('fault',?,?)",
                &[id, &encode(&Change::Resolved(id.into()))?],
            )?;
        }
        Ok(())
    }
    fn expire_details(&self, before: Instant) -> Result<bool> {
        let ids = self.0.documents(
            "UPDATE message_deliveries SET trail=NULL WHERE id IN (
            SELECT m.id FROM message_deliveries m JOIN notification_outbox q ON q.delivery=m.id
            WHERE trail IS NOT NULL AND q.status IN ('sent','cancelled','failed')
            AND julianday(trail->>'$.job.updatedAt')<julianday(?) LIMIT 32) RETURNING id AS doc",
            &[&before.to_rfc3339()],
        )?;
        for id in &ids {
            self.delivery_changed(id)?;
        }
        Ok(ids.len() == 32)
    }
}

impl<D: Sql> PlatformChanges for PlatformStore<D> {
    fn add_membership(&self, school: &SchoolId, subject: &SubjectId) -> Result<()> {
        self.0.0.execute(
            "INSERT OR IGNORE INTO membership_index(subject,school) VALUES(?,?)",
            &[subject.as_str(), school.as_str()],
        )
    }
    fn watermark(&self, school: &SchoolId) -> Result<u64> {
        Ok(self
            .0
            .query(
                "SELECT CAST(through AS TEXT) AS doc FROM school_watermarks WHERE school=?",
                &[school.as_str()],
            )?
            .pop()
            .unwrap_or_default())
    }
    fn advance_watermark(&self, school: &SchoolId, through: u64) -> Result<()> {
        self.0.0.execute("INSERT INTO school_watermarks(school,through) VALUES(?,CAST(? AS INTEGER)) ON CONFLICT(school) DO UPDATE SET through=excluded.through",&[school.as_str(),&through.to_string()])
    }
    fn update_delivery(&self, d: &Delivery) -> Result<()> {
        let saved=self.0.0.documents("INSERT INTO message_deliveries(doc,trail) VALUES(?,nullif(?,'')) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc,trail=excluded.trail WHERE school=excluded.school AND subject=excluded.subject RETURNING id AS doc",
            &[&encode(&d.message)?,&d.trail.as_ref().map(encode).transpose()?.unwrap_or_default()])?;
        if saved.is_empty() {
            return Err(Error::Forbidden);
        }
        let summary = &d.message.summary;
        let outcomes = d.outcomes();
        let flag = |status| {
            if outcomes.iter().any(|v| v.confirmation == status) {
                "1"
            } else {
                "0"
            }
        };
        self.0.0.execute("INSERT OR REPLACE INTO delivery_summary(id,created_at,failed,uncertain,summary_only) VALUES(?,?,?,?,?)",
            &[&summary.id,&documents::iso(summary.created_at),flag(Confirmation::Failed),flag(Confirmation::Uncertain),if d.trail.is_none(){"1"}else{"0"}])
    }
    fn active_day(&self, school: &SchoolId, day: NaiveDate) -> Result<()> {
        self.0.0.execute(
            "INSERT OR IGNORE INTO daily_usage(school,day,kind,requests) VALUES(?,?,'human',1)",
            &[school.as_str(), &day.to_string()],
        )
    }
    fn failed(&self, school: &SchoolId, f: &Fault, at: Instant) -> Result<()> {
        self.0.0.execute("INSERT INTO platform_jobs(id,school,status,version,kind,failure_code,attempts,updated_at) VALUES(?,?,'failed',1,?,?,CAST(? AS INTEGER),?)",
            &[&f.id,school.as_str(),&f.kind,&f.failure_code,&f.attempts.to_string(),&documents::iso(at)])?;
        self.0
            .0
            .execute("INSERT INTO retryable_sources(id) VALUES(?)", &[&f.id])
    }
    fn resolved(&self, school: &SchoolId, id: &str) -> Result<()> {
        self.0.0.execute("DELETE FROM platform_jobs WHERE school=? AND id=? AND id IN (SELECT id FROM retryable_sources)",&[school.as_str(),id])
    }
    fn pending_retry(&self) -> Result<Option<Ticket>> {
        Ok(self.0.query("SELECT json_object('id',r.id,'school',r.school) AS doc FROM school_retries r JOIN tenants t ON t.id=r.school WHERE t.active=1 ORDER BY r.rowid LIMIT 1",&[])?.pop())
    }
    fn complete_retry(&self, ticket: &Ticket, accepted: bool, now: Instant) -> Result<()> {
        if accepted {
            self.resolved(&ticket.school, &ticket.id)
        } else {
            self.0.0.execute("UPDATE platform_jobs SET status='failed',failure_code='SOURCE_CHANGED',version=0,updated_at=? WHERE id=? AND school=?",&[&documents::iso(now),&ticket.id,ticket.school.as_str()])?;
            self.0.0.execute(
                "DELETE FROM school_retries WHERE id=? AND school=?",
                &[&ticket.id, ticket.school.as_str()],
            )
        }
    }
}
impl<D: Sql> LanguageStore for Store<D> {
    fn save_language(&self, v: &LanguageChange) -> Result<()> {
        self.0.execute("INSERT INTO account_languages(subject,locale,revision) VALUES(?1,?2->>'$',CAST(?3 AS INTEGER))
             ON CONFLICT(subject) DO UPDATE SET locale=excluded.locale,revision=excluded.revision
             WHERE excluded.revision > account_languages.revision",
            &[v.account_id.as_str(),&encode(&v.locale)?,&v.version.to_string()])
    }
}
impl<D: Sql> LanguageStore for PlatformStore<D> {
    fn save_language(&self, v: &LanguageChange) -> Result<()> {
        self.0.save_language(v)
    }
}
impl<D: Sql> LanguageQueue for PlatformStore<D> {
    fn pending_language(&self) -> Result<Option<(SchoolId, LanguageChange)>> {
        Ok(self.0.query("SELECT json_array(q.school,json_object('accountId',q.subject,'version',q.revision,'locale',a.locale)) AS doc
           FROM language_outbox q JOIN account_languages a ON a.subject=q.subject AND q.revision=a.revision ORDER BY q.rowid LIMIT 1",&[])?.pop())
    }
    fn acknowledged_language(&self, school: &SchoolId, v: &LanguageChange) -> Result<()> {
        self.0.0.execute("DELETE FROM language_outbox WHERE subject=? AND school=? AND revision=CAST(? AS INTEGER)",
             &[v.account_id.as_str(),school.as_str(),&v.version.to_string()])
    }
}
