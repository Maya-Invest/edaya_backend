use crate::{Sql, Store};
use edaya_school::{
    domain::{people::family::Guardian, *},
    ports::access::Profiles,
};

impl<D: Sql> Profiles for Store<D> {
    fn guardian(&self, id: &ActorId) -> Result<Guardian> {
        self.one("SELECT doc FROM guardians WHERE id=?", id.as_str())
    }
    fn linked(&self, id: &ActorId) -> Result<Vec<StudentId>> {
        self.query("SELECT json_quote(student) AS doc FROM guardian_links WHERE guardian=? ORDER BY student",&[id.as_str()])
    }
    fn profiles(&self, subject: &SubjectId) -> Result<Vec<Profile>> {
        self.query(
            "SELECT doc FROM profiles WHERE subject=?",
            &[subject.as_str()],
        )
    }
    fn has_year(&self, id: &YearId) -> Result<bool> {
        Ok(!self
            .0
            .documents("SELECT id AS doc FROM years WHERE id=?", &[id.as_str()])?
            .is_empty())
    }
}
