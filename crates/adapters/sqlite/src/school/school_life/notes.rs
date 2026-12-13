use crate::{Sql, Store, common::encode};
use edaya_school::domain::{Result, StudentId, YearId};

use crate::school::read_models::records::year_grants;
use edaya_school::domain::school_life::*;
use edaya_school::ports::{read_models::YearScopes, school_life::SchoolLife};

const VISIBLE:&str=" WHERE EXISTS (SELECT 1 FROM json_each(?1) y WHERE y.value->>'$.all'
    OR r.student IN(SELECT value FROM json_each(y.value,'$.ids'))
    OR EXISTS (SELECT 1 FROM enrollments e WHERE e.student=r.student AND e.status='active'
       AND e.class IN(SELECT value FROM json_each(y.value,'$.classes')) AND e.doc->>'$.academicYearId'=y.value->>'$.id'))";
impl<D: Sql> SchoolLife for Store<D> {
    fn calendar_events(&self, year: Option<&YearId>) -> Result<Vec<CalendarEntry>> {
        self.query(
            "SELECT doc FROM calendar_events WHERE (?1='' OR year=?1) ORDER BY id",
            &[year.map_or("", YearId::as_str)],
        )
    }
    fn calendar_event(&self, id: &str) -> Result<Option<CalendarEntry>> {
        Ok(self
            .query("SELECT doc FROM calendar_events WHERE id=?", &[id])?
            .pop())
    }
    fn put_event(&self, event: &CalendarEntry) -> Result<()> {
        self.0.execute("INSERT OR IGNORE INTO reminder_changes(event,resource)
          SELECT 'calendar.event_reminder',?1 WHERE NOT EXISTS (SELECT 1 FROM calendar_events WHERE id=?1
             AND doc->>'$.kind' IS ?2->>'$.kind' AND doc->>'$.scopeKind' IS ?2->>'$.scopeKind' AND doc->>'$.scopeId' IS ?2->>'$.scopeId'
             AND doc->>'$.startDate' IS ?2->>'$.startDate' AND doc->>'$.endDate' IS ?2->>'$.endDate')",&[&event.id,&encode(event)?])?;
        self.0.execute("INSERT INTO calendar_events(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&encode(event)?])
    }
    fn drop_event(&self, id: &str) -> Result<()> {
        self.0.execute("INSERT OR IGNORE INTO reminder_changes(event,resource) VALUES('calendar.event_reminder',?)",&[id])?;
        self.0
            .execute("DELETE FROM calendar_events WHERE id=?", &[id])
    }
    fn notes_in(&self, scope: &YearScopes, student: Option<&StudentId>) -> Result<Vec<Note>> {
        self.query(&format!("SELECT r.doc FROM student_notes r {VISIBLE} AND (?2='' OR r.student=?2) ORDER BY r.id"),&[&encode(&year_grants(scope))?,student.map_or("",StudentId::as_str)])
    }
    fn note(&self, id: &str) -> Result<Option<Note>> {
        Ok(self
            .query("SELECT doc FROM student_notes WHERE id=?", &[id])?
            .pop())
    }
    fn put_note(&self, note: &Note) -> Result<()> {
        self.0.execute("INSERT INTO student_notes(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&encode(note)?])
    }
    fn health_in(&self, scope: &YearScopes) -> Result<Vec<Health>> {
        self.query(
            &format!("SELECT r.doc FROM student_health r {VISIBLE} ORDER BY r.id"),
            &[&encode(&year_grants(scope))?],
        )
    }
    fn profile_for_student(&self, student: &StudentId) -> Result<Option<Health>> {
        Ok(self
            .query(
                "SELECT doc FROM student_health WHERE student=?",
                &[student.as_str()],
            )?
            .pop())
    }
    fn health_by_id(&self, id: &str) -> Result<Option<Health>> {
        Ok(self
            .query("SELECT doc FROM student_health WHERE id=?", &[id])?
            .pop())
    }
    fn put_health(&self, profile: &Health) -> Result<()> {
        self.0.execute("INSERT INTO student_health(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&encode(profile)?])
    }
}
