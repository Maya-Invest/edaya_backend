use super::*;
use edaya_application::notifications::{Event, Notifications};
use edaya_domain::{conversation::Thread, family::GuardianLink};
impl<D: Sql> Notifications for Store<D> {
    fn pending_notices(&self) -> Result<Vec<Event>> {
        let mut rows:Vec<Event>= self.query("SELECT json_array(scope,event,resource) AS doc FROM command_outbox WHERE processed_at IS NULL
             AND event IN('attendance.recorded','attendance.corrected','incident.recorded','report_card.published','report_card.revised','assessment.result_recorded','assessment.result_corrected',
                'requestTeacherCorrection','reviseTeacherCorrection','approveTeacherCorrection','rejectTeacherCorrection','assessment.correction_requested','approveAssessmentMarksCorrection','rejectAssessmentMarksCorrection',
                'student_photo.reviewed','conversation.message')
             ORDER BY rowid LIMIT 64",&[])?;
        rows.extend(self.query::<Event>("SELECT json_array('feedback', 'family_feedback.' || event,campaign) AS doc FROM feedback_outbox WHERE processed_at IS NULL ORDER BY rowid LIMIT 64",&[])?);
        rows.extend(self.query::<Event>("SELECT json_array('reminder', event,resource) AS doc FROM reminder_changes ORDER BY rowid LIMIT 64",&[])?);
        Ok(rows)
    }
    fn consumed(&self, ev: &Event, now: Instant) -> Result<()> {
        if ev.0 == "reminder" {
            return self.0.execute(
                "DELETE FROM reminder_changes WHERE event=? AND resource=?",
                &[&ev.1, &ev.2],
            );
        }
        if ev.0 == "feedback" {
            return self.0.execute(
                "UPDATE feedback_outbox SET processed_at=? WHERE campaign=? AND event=?",
                &[
                    &now.to_rfc3339(),
                    &ev.2,
                    ev.1.strip_prefix("family_feedback.")
                        .ok_or(Error::Storage)?,
                ],
            );
        }
        self.0.execute(
            "UPDATE command_outbox SET processed_at=? WHERE scope=? AND event=?",
            &[&now.to_rfc3339(), &ev.0, &ev.1],
        )
    }
    fn contacts_for(&self, students: &[StudentId]) -> Result<Vec<(GuardianLink, Guardian)>> {
        self.query("SELECT json_array(json(l.doc),json(g.doc)) AS doc FROM guardian_links l JOIN guardians g ON g.id=l.guardian WHERE l.student IN(SELECT value FROM json_each(?)) ORDER BY l.id",&[&encode(&students)?])
    }
    fn cancel_scheduled(&self, key: &str) -> Result<()> {
        self.0.execute("UPDATE notification_outbox SET status='cancelled' WHERE status='pending' AND delivery IN(SELECT id FROM message_deliveries WHERE doc->>'$.sourceKey'=?)",&[key])
    }
    fn reschedule(&self, key: &str, ids: &[String], at: Instant) -> Result<()> {
        self.0.execute("UPDATE notification_outbox SET next_attempt=?1,status='pending' WHERE status IN ('pending','cancelled') AND delivery IN (SELECT value FROM json_each(?2)) AND delivery IN (SELECT id FROM message_deliveries WHERE doc->>'$.sourceKey'=?3)",&[&at.to_rfc3339(),&encode(&ids)?,key])
    }
    fn conversation_by_id(&self, id: &str) -> Result<Option<Thread>> {
        Ok(self
            .query("SELECT doc FROM conversations WHERE id=?", &[id])?
            .pop())
    }
}
