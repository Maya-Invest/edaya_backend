use crate::{Sql, Store, common::encode};
use edaya_kernel::{delivery::Delivery, projections::*};
use edaya_school::{
    domain::{read_models::projections::Source, *},
    ports::read_models::SchoolChanges,
};
use uuid::Uuid;

impl<D: Sql> Store<D> {
    pub(in crate::school) fn delivery_changed(&self, id: &str) -> Result<()> {
        self.0.execute(
            "INSERT OR REPLACE INTO school_changes(kind,resource) VALUES('delivery',?)",
            &[id],
        )
    }
    pub(in crate::school) fn track_failure(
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
        // Load current delivery state and inline changes together, in serial order.
        // A missing delivery must fail the batch before its watermark can advance.
        let rows = self.query::<(u64, Option<Change>, Option<Box<Delivery>>)>(
            "SELECT json_array(c.serial, json(c.payload),
                    CASE WHEN d.id IS NOT NULL THEN json_object('message', json(d.doc), 'trail', json(d.trail)) END
                ) AS doc
             FROM school_changes c
             LEFT JOIN message_deliveries d ON c.payload IS NULL AND d.id = c.resource
             ORDER BY c.serial LIMIT 16",
            &[],
        )?;
        let mut through = 0;
        let mut changes = Vec::with_capacity(rows.len());
        for (seq, payload, delivery) in rows {
            through = seq;
            changes.push(
                payload
                    .or_else(|| delivery.map(Change::Delivery))
                    .ok_or(Error::Storage)?,
            );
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

impl<D: Sql> LanguageStore for Store<D> {
    fn save_language(&self, v: &LanguageChange) -> Result<()> {
        self.0.execute("INSERT INTO account_languages(subject,locale,revision) VALUES(?1,?2->>'$',CAST(?3 AS INTEGER))
             ON CONFLICT(subject) DO UPDATE SET locale=excluded.locale,revision=excluded.revision
             WHERE excluded.revision > account_languages.revision",
            &[v.account_id.as_str(),&encode(&v.locale)?,&v.version.to_string()])
    }
}
