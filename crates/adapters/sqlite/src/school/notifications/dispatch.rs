use crate::dispatch::{PAGE, Publication, begin, publication};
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
    ports::notifications::{DeliveryAttempts, DeliveryReceipts, Queue},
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

    fn devices(&self, account: &Account) -> Result<Vec<Device>> {
        self.query(
            "SELECT json_object('provider', provider, 'installation', installation, 'token', token) AS doc
             FROM push_devices WHERE subject = ? AND profile = ? AND app = json_extract(?, '$')
             ORDER BY updated DESC LIMIT 100",
            &[account.subject_id.as_str(), account.profile_id.as_str(), &encode(&account.kind)?],
        )
    }
}

impl<D: Sql> DeliveryReceipts for Store<D> {
    fn persist_receipt(&self, item: &Delivery) -> Result<()> {
        let id = &item.message.summary.id;
        let trail = item.trail.as_ref().ok_or(Error::Storage)?;
        self.0.execute(
            "UPDATE message_deliveries SET doc=?,trail=? WHERE id=?",
            &[&encode(&item.message)?, &encode(trail)?, id],
        )?;
        // Leave current leases, attempt counters and scheduled retries alone.
        if trail.job.status == "sent" {
            self.0.execute("UPDATE notification_outbox SET status='sent',last_failure=NULL WHERE delivery=? AND status='failed'", &[id])?;
        }
        self.delivery_changed(id)
    }
}

impl<D: Sql> DeliveryAttempts for Store<D> {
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
        self.0.execute(
            "DELETE FROM dispatch_leases WHERE kind='delivery' AND id=?",
            &[id],
        )?;
        self.delivery_changed(id)
    }
}

impl<D: Sql> Store<D> {
    pub fn publish_deliveries(&self, now: Instant) -> Result<Publication> {
        let (expires, capacity) = begin(&self.0, now)?;
        let limit = PAGE.min(capacity);
        if limit == 0 {
            return publication(&self.0, vec![], None, now);
        }
        // Read the two ranges of the deadline index separately. A single OR
        // forces SQLite to walk future deliveries when the due set is small.
        let mut tickets = self.0.documents(
            "INSERT OR REPLACE INTO dispatch_leases(kind,id,version,expires)
             SELECT 'delivery',q.delivery,q.attempts,?1 FROM notification_outbox q INDEXED BY due_notifications
             WHERE q.status IN ('pending','sending') AND julianday(q.next_attempt) IS NULL AND q.next_attempt IS NULL
             AND NOT EXISTS(SELECT 1 FROM dispatch_leases l WHERE l.kind='delivery' AND l.id=q.delivery AND l.version=q.attempts)
             ORDER BY q.rowid LIMIT ?2 RETURNING ticket AS doc",
            &[&expires, &limit.to_string()])?;
        if tickets.len() < limit {
            tickets.extend(self.0.documents(
                "INSERT OR REPLACE INTO dispatch_leases(kind,id,version,expires)
                 SELECT 'delivery',q.delivery,q.attempts,?1 FROM notification_outbox q INDEXED BY due_notifications
                 WHERE q.status IN ('pending','sending') AND julianday(q.next_attempt)<=julianday(?2)
                 AND NOT EXISTS(SELECT 1 FROM dispatch_leases l WHERE l.kind='delivery' AND l.id=q.delivery AND l.version=q.attempts)
                 ORDER BY julianday(q.next_attempt),q.rowid LIMIT ?3 RETURNING ticket AS doc",
                &[&expires, &now.to_rfc3339(), &(limit-tickets.len()).to_string()])?);
        }
        let future = self.query(
            "SELECT json_quote(next_attempt) AS doc FROM notification_outbox INDEXED BY due_notifications
             WHERE status IN ('pending','sending') AND julianday(next_attempt)>julianday(?)
             ORDER BY julianday(next_attempt),rowid LIMIT 1", &[&now.to_rfc3339()])?.pop();
        publication(&self.0, tickets, future, now)
    }

    pub fn delivery_candidate(&self, ticket: &str, now: Instant) -> Result<Option<Candidate>> {
        Ok(self.query("SELECT json_object(
             'id',m.id,'version',q.attempts,'at',q.next_attempt,
             'account',json_object('schoolId',m.school,'kind',m.kind,'subjectId',m.subject,'profileId',m.recipient)
             ) AS doc FROM dispatch_leases l JOIN notification_outbox q ON q.delivery=l.id AND q.attempts=l.version
             JOIN message_deliveries m ON m.id=q.delivery
             WHERE l.ticket=? AND l.kind='delivery' AND q.status IN ('pending','sending')
             AND (q.next_attempt IS NULL OR julianday(q.next_attempt)<=julianday(?))",
             &[ticket,&now.to_rfc3339()])?.pop())
    }
}
