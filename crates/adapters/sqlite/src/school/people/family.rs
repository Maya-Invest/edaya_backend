use crate::school::read_models::profiles;
use crate::{Sql, Store, common::encode};
use edaya_school::domain::{
    people::family::{Guardian, GuardianLink},
    *,
};

use edaya_school::domain::school_life::attendance::{Record, Sheet};
use edaya_school::ports::people::{Catalog, Families, Page};

impl<D: Sql> Catalog for Store<D> {
    fn school_info(&self) -> Result<School> {
        self.query("SELECT doc FROM school WHERE slot=1", &[])?
            .pop()
            .ok_or(Error::Forbidden)
    }
    fn school_years(&self) -> Result<Vec<AcademicYear>> {
        self.query("SELECT doc FROM years ORDER BY rowid", &[])
    }
}

impl<D: Sql> Families for Store<D> {
    fn relationship(&self, g: &ActorId, s: &StudentId) -> Result<Option<GuardianLink>> {
        Ok(self
            .query(
                "SELECT doc FROM guardian_links WHERE guardian=? AND student=?",
                &[g.as_str(), s.as_str()],
            )?
            .pop())
    }
    fn priority_taken(&self, row: &GuardianLink) -> Result<bool> {
        let Some(priority) = row.emergency_contact_priority else {
            return Ok(false);
        };
        Ok(!self.0.documents("SELECT '1' AS doc FROM guardian_links WHERE student=? AND guardian<>? AND priority=? LIMIT 1",
            &[row.student_id.as_str(),row.guardian_id.as_str(),&priority.to_string()])?.is_empty())
    }
    fn store_link(&self, row: &GuardianLink) -> Result<()> {
        if !self
            .0
            .documents(
                "SELECT '1' AS doc FROM guardian_links WHERE id=? AND (guardian<>? OR student<>?)",
                &[&row.id, row.guardian_id.as_str(), row.student_id.as_str()],
            )?
            .is_empty()
        {
            return Err(Error::Conflict(
                "GUARDIAN_LINK_ID_ALREADY_EXISTS",
                "Guardian link ID already exists".into(),
            ));
        }
        self.0.execute("INSERT INTO guardian_links(doc) VALUES (?) ON CONFLICT(guardian,student) DO UPDATE SET doc=excluded.doc",&[&encode(row)?])
    }
    fn children(&self, guardian: &ActorId) -> Result<Vec<Student>> {
        self.query("SELECT s.doc FROM students s JOIN guardian_links l ON l.student=s.id WHERE l.guardian=? ORDER BY s.rowid",&[guardian.as_str()])
    }
    fn placements(&self, guardian: &ActorId) -> Result<Vec<(Enrollment, String)>> {
        self.query("SELECT json_array(json(e.doc),json_extract(c.doc,'$.name')) AS doc
            FROM enrollments e JOIN classes c ON c.id=e.class JOIN guardian_links l ON e.student=l.student
            WHERE l.guardian=? ORDER BY e.rowid",&[guardian.as_str()])
    }
    fn marks(
        &self,
        guardian: &ActorId,
        year: &YearId,
        student: &StudentId,
        page: Page,
    ) -> Result<Vec<Record>> {
        self.query("SELECT m.doc FROM attendance_marks m JOIN attendance_sheets s ON m.sheet=s.id
            JOIN classes c ON c.id=s.class JOIN guardian_links l ON l.student=m.student
            WHERE l.guardian=? AND c.year=? AND m.student=? AND json_extract(s.doc,'$.status')='submitted'
            ORDER BY m.rowid LIMIT ? OFFSET ?",&[guardian.as_str(),year.as_str(),student.as_str(),&page.limit.to_string(),&page.offset.to_string()])
    }
    fn sheets(
        &self,
        guardian: &ActorId,
        year: &YearId,
        ids: &[SheetId],
        page: Page,
    ) -> Result<Vec<Sheet>> {
        self.query("SELECT s.doc FROM attendance_sheets s JOIN classes c ON c.id=s.class
            WHERE c.year=? AND s.id IN (SELECT value FROM json_each(?)) AND json_extract(s.doc,'$.status')='submitted'
            AND EXISTS(SELECT 1 FROM attendance_marks m JOIN guardian_links l ON l.student=m.student
              WHERE m.sheet=s.id AND l.guardian=?) ORDER BY s.rowid LIMIT ? OFFSET ?",
            &[year.as_str(),&encode(&ids)?,guardian.as_str(),&page.limit.to_string(),&page.offset.to_string()])
    }
    fn drop_link(&self, row: &GuardianLink) -> Result<()> {
        self.0
            .execute("DELETE FROM guardian_links WHERE id=?", &[&row.id])
    }
    fn save_guardian(&self, g: &Guardian) -> Result<()> {
        profiles::save_guardian(&self.0, g, true)
    }
}
