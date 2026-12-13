use crate::{Sql, Store, common::encode};
use edaya_school::{
    domain::{
        Error, Instant, Result,
        notifications::{
            delivery::Delivery,
            dispatch::{Candidate, Device, Scope},
            messaging::Account,
        },
    },
    ports::notifications::Queue,
};

impl<D: Sql> Queue for Store<D> {
    fn next_delivery(&self) -> Result<Option<Candidate>> {
        // The status index would sort every pending job. Read the head of the
        // school queue in deadline order, including retries already in flight.
        let rows = self.query(
            "SELECT json_object(
                'id', m.id, 'version', q.attempts, 'at', q.next_attempt,
                'account', json_object('schoolId', m.school, 'kind', m.kind,
                                       'subjectId', m.subject, 'profileId', m.recipient)
             ) AS doc
             FROM notification_outbox q INDEXED BY due_notifications
             JOIN message_deliveries m ON m.id = q.delivery
             WHERE q.status IN ('pending','sending')
             ORDER BY julianday(q.next_attempt), q.rowid LIMIT 1",
            &[],
        )?;
        Ok(rows.into_iter().next())
    }

    fn dispatch_scope(&self, id: &str, version: u32, at: Instant) -> Result<Option<Scope>> {
        Ok(self.query(
            "SELECT scope AS doc FROM notification_outbox
             WHERE delivery = ? AND attempts = CAST(? AS INTEGER) AND status IN ('pending','sending')
               AND (next_attempt IS NULL OR julianday(next_attempt) <= julianday(?))",
            &[id, &version.to_string(), &at.to_rfc3339()],
        )?.pop())
    }

    fn persist_attempt(&self, item: &Delivery, next: Option<Instant>) -> Result<()> {
        let trail = item.trail.as_ref().ok_or(Error::Storage)?;
        let id = &item.message.summary.id;
        self.0.execute(
            "UPDATE message_deliveries SET doc = ?, trail = ? WHERE id = ?",
            &[&encode(&item.message)?, &encode(trail)?, id],
        )?;
        self.0.execute(
            "UPDATE notification_outbox
             SET status = ?, attempts = attempts + 1, next_attempt = nullif(?, ''), last_failure = nullif(?, '')
             WHERE delivery = ?",
            &[&trail.job.status, &next.map(|d| d.to_rfc3339()).unwrap_or_default(),
              trail.job.failure_reason.as_deref().unwrap_or_default(), id],
        )?;
        self.delivery_changed(id)
    }

    fn devices(&self, account: &Account) -> Result<Vec<Device>> {
        self.query(
            "SELECT json_object('provider', provider, 'installation', installation, 'token', token) AS doc
             FROM push_devices WHERE subject = ? AND profile = ? AND app = json_extract(?, '$')
             ORDER BY updated DESC LIMIT 100",
            &[account.subject_id.as_str(), account.profile_id.as_str(), &encode(&account.kind)?],
        )
    }
}
