use super::PlatformStore;
use crate::{Sql, common::encode};
use chrono::NaiveDate;
use edaya_kernel::delivery::{Confirmation, Delivery};
use edaya_platform::domain::{projections::*, *};
use edaya_platform::ports::{LanguageQueue, LanguageStore, PlatformChanges};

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
            &[&summary.id,&super::store::iso(summary.created_at),flag(Confirmation::Failed),flag(Confirmation::Uncertain),if d.trail.is_none(){"1"}else{"0"}])
    }
    fn active_day(&self, school: &SchoolId, day: NaiveDate) -> Result<()> {
        self.0.0.execute(
            "INSERT OR IGNORE INTO daily_usage(school,day,kind,requests) VALUES(?,?,'human',1)",
            &[school.as_str(), &day.to_string()],
        )
    }
    fn failed(&self, school: &SchoolId, f: &Fault, at: Instant) -> Result<()> {
        self.0.0.execute("INSERT INTO platform_jobs(id,school,status,version,kind,failure_code,attempts,updated_at) VALUES(?,?,'failed',1,?,?,CAST(? AS INTEGER),?)",
            &[&f.id,school.as_str(),&f.kind,&f.failure_code,&f.attempts.to_string(),&super::store::iso(at)])?;
        self.0
            .0
            .execute("INSERT INTO retryable_sources(id) VALUES(?)", &[&f.id])
    }
    fn resolved(&self, school: &SchoolId, id: &str) -> Result<()> {
        self.0.0.execute("DELETE FROM platform_jobs WHERE school=? AND id=? AND EXISTS (SELECT 1 FROM retryable_sources WHERE id=?2)",&[school.as_str(),id])
    }
    fn pending_retry(&self) -> Result<Option<Ticket>> {
        Ok(self.0.query("SELECT json_object('id',r.id,'school',r.school) AS doc FROM school_retries r JOIN tenants t ON t.id=r.school WHERE t.active=1 ORDER BY r.rowid LIMIT 1",&[])?.pop())
    }
    fn complete_retry(&self, ticket: &Ticket, accepted: bool, now: Instant) -> Result<()> {
        if accepted {
            self.resolved(&ticket.school, &ticket.id)
        } else {
            self.0.0.execute("UPDATE platform_jobs SET status='failed',failure_code='SOURCE_CHANGED',version=0,updated_at=? WHERE id=? AND school=?",&[&super::store::iso(now),&ticket.id,ticket.school.as_str()])?;
            self.0.0.execute(
                "DELETE FROM school_retries WHERE id=? AND school=?",
                &[&ticket.id, ticket.school.as_str()],
            )
        }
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
