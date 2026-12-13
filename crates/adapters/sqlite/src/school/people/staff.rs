use crate::{Sql, Store, common::encode};
use edaya_school::domain::{academics::catalog::StaffMember, *};

use edaya_school::domain::people::staff::Assignment;
use edaya_school::ports::people::{StaffReads, StaffWrites};

impl<D: Sql> StaffReads for Store<D> {
    fn authored_notes(&self, id: &ActorId) -> Result<bool> {
        Ok(!self
            .0
            .documents(
                "SELECT id AS doc FROM student_notes WHERE author=? LIMIT 1",
                &[id.as_str()],
            )?
            .is_empty())
    }
    fn incident_dependency(&self, id: &ActorId) -> Result<bool> {
        Ok(!self.0.documents("SELECT id AS doc FROM incidents WHERE reporter=?1 OR doc->>'$.resolvedByStaffId'=?1 UNION ALL SELECT id AS doc FROM applied_discipline WHERE doc->>'$.assignedByStaffId'=?1 LIMIT 1",&[id.as_str()])?.is_empty())
    }
    fn manual_grants(&self, staff: &ActorId, year: &YearId) -> Result<Vec<Grant>> {
        self.query("SELECT doc FROM permission_assignments WHERE staff=? AND year=? AND status='active' ORDER BY permission",&[staff.as_str(),year.as_str()])
    }
    fn members(&self) -> Result<Vec<StaffMember>> {
        self.query("SELECT doc FROM staff_members ORDER BY rowid", &[])
    }
    fn responsibilities(
        &self,
        staff: Option<&ActorId>,
        year: Option<&YearId>,
    ) -> Result<Vec<Assignment>> {
        match (staff, year) {
            (Some(id), Some(y)) => self.query(
                "SELECT doc FROM staff_assignments WHERE staff=? AND year=? ORDER BY id",
                &[id.as_str(), y.as_str()],
            ),
            (Some(id), None) => self.query(
                "SELECT doc FROM staff_assignments WHERE staff=? ORDER BY id",
                &[id.as_str()],
            ),
            (None, Some(y)) => self.query(
                "SELECT doc FROM staff_assignments WHERE year=? ORDER BY id",
                &[y.as_str()],
            ),
            (None, None) => self.query("SELECT doc FROM staff_assignments ORDER BY id", &[]),
        }
    }
    fn assignment_class(&self, id: &ClassId) -> Result<Class> {
        self.one("SELECT doc FROM classes WHERE id=?", id.as_str())
    }
    fn assignment_assessment(&self, id: &str) -> Result<edaya_school::domain::assessments::Sheet> {
        self.one("SELECT doc FROM assessment_events WHERE id=?", id)
    }
    fn assignment_lesson(
        &self,
        id: &LessonId,
    ) -> Result<edaya_school::domain::school_life::attendance::Lesson> {
        edaya_school::ports::school_life::Attendance::lesson(self, id)
    }
}

impl<D: Sql> StaffWrites for Store<D> {
    fn store_member(&self, row: &StaffMember) -> Result<()> {
        self.0.execute("INSERT INTO staff_members(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&encode(row)?])
    }
    fn delete_member(&self, id: &ActorId) -> Result<()> {
        self.0.execute(
            "DELETE FROM profiles WHERE kind='staff' AND actor=?",
            &[id.as_str()],
        )?;
        self.0
            .execute("DELETE FROM staff_members WHERE id=?", &[id.as_str()])
    }
    fn staff_assignment(&self, id: &str) -> Result<Option<Assignment>> {
        Ok(self
            .query("SELECT doc FROM staff_assignments WHERE id=?", &[id])?
            .pop())
    }
    fn save_responsibility(&self, row: &Assignment) -> Result<()> {
        self.0.execute("INSERT INTO staff_assignments(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&encode(row)?])
    }
    fn delete_responsibility(&self, id: &str) -> Result<()> {
        self.0
            .execute("DELETE FROM staff_assignments WHERE id=?", &[id])
    }
}
