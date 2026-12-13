use crate::{Sql, Store, common::encode};
use edaya_school::{
    domain::{
        Error, Instant, Result, StudentId,
        communications::conversation::Thread,
        people::family::{Guardian, GuardianLink},
    },
    ports::notifications::{Event, Notifications},
};

impl<D: Sql> Notifications for Store<D> {
    fn pending_notices(&self) -> Result<Vec<Event>> {
        self.query(include_str!("sql/pending.sql"), &[])
    }

    fn consumed(&self, (scope, event, resource): &Event, now: Instant) -> Result<()> {
        match scope.as_str() {
            "reminder" => self.0.execute(
                "DELETE FROM reminder_changes WHERE event = ? AND resource = ?",
                &[event, resource],
            ),
            "feedback" => self.0.execute(
                "UPDATE feedback_outbox SET processed_at = ? WHERE campaign = ? AND event = ?",
                &[
                    &now.to_rfc3339(),
                    resource,
                    event
                        .strip_prefix("family_feedback.")
                        .ok_or(Error::Storage)?,
                ],
            ),
            _ => self.0.execute(
                "UPDATE command_outbox SET processed_at = ? WHERE scope = ? AND event = ?",
                &[&now.to_rfc3339(), scope, event],
            ),
        }
    }

    fn contacts_for(&self, students: &[StudentId]) -> Result<Vec<(GuardianLink, Guardian)>> {
        self.query(
            "SELECT json_array(json(l.doc), json(g.doc)) AS doc
             FROM guardian_links l JOIN guardians g ON g.id = l.guardian
             WHERE l.student IN (SELECT value FROM json_each(?)) ORDER BY l.id",
            &[&encode(&students)?],
        )
    }

    fn cancel_scheduled(&self, key: &str) -> Result<()> {
        self.0.execute(
            "UPDATE notification_outbox SET status = 'cancelled'
             WHERE status = 'pending' AND delivery IN (
                SELECT id FROM message_deliveries WHERE doc->>'$.sourceKey' = ?
             )",
            &[key],
        )
    }

    fn reschedule(&self, key: &str, ids: &[String], at: Instant) -> Result<()> {
        self.0.execute(
            "UPDATE notification_outbox SET next_attempt = ?1, status = 'pending'
             WHERE status IN ('pending','cancelled') AND delivery IN (
                SELECT d.id FROM json_each(?2) AS requested
                JOIN message_deliveries d ON d.id = requested.value
                WHERE d.doc->>'$.sourceKey' = ?3
             )",
            &[&at.to_rfc3339(), &encode(&ids)?, key],
        )
    }

    fn conversation_by_id(&self, id: &str) -> Result<Option<Thread>> {
        Ok(self
            .query("SELECT doc FROM conversations WHERE id = ?", &[id])?
            .pop())
    }
}
