use crate::{Sql, Store, common::encode};
use edaya_school::{
    domain::*,
    ports::enrollment::{Placements, Rosters},
};

impl<D: Sql> Placements for Store<D> {
    fn class(&self, id: &ClassId) -> Result<Class> {
        self.one("SELECT doc FROM classes WHERE id=?", id.as_str())
    }
    fn student(&self, id: &StudentId) -> Result<Student> {
        self.one("SELECT doc FROM students WHERE id=?", id.as_str())
    }
    fn enrollment(&self, id: &EnrollmentId) -> Result<Option<Enrollment>> {
        Ok(self
            .query("SELECT doc FROM enrollments WHERE id=?", &[id.as_str()])?
            .pop())
    }
    fn history(&self, student: &StudentId) -> Result<Vec<Enrollment>> {
        self.query(
            "SELECT doc FROM enrollments WHERE student=? ORDER BY ordinal",
            &[student.as_str()],
        )
    }
    fn occupancy(&self, class: &ClassId) -> Result<u32> {
        self.one("SELECT CAST(count(*) AS TEXT) AS doc FROM enrollments WHERE class=? AND status='active'",class.as_str())
    }
    fn insert(&self, e: &Enrollment) -> Result<()> {
        self.0
            .execute("INSERT INTO enrollments(doc) VALUES (?)", &[&encode(e)?])
    }
    fn update(&self, e: &Enrollment) -> Result<()> {
        self.0.execute(
            "UPDATE enrollments SET doc=? WHERE id=?",
            &[&encode(e)?, e.id.as_str()],
        )
    }
}

impl<D: Sql> Rosters for Store<D> {
    fn roster_class(&self, id: &ClassId) -> Result<Class> {
        self.class(id)
    }
    fn active_students(&self, id: &ClassId) -> Result<Vec<Student>> {
        self.query("SELECT s.doc AS doc FROM enrollments e JOIN students s ON s.id=e.student WHERE e.class=? AND e.status='active' ORDER BY e.rowid",&[id.as_str()])
    }
}
