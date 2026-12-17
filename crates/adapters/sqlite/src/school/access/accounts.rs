use crate::{Sql, Store};
use edaya_school::domain::{Result, SubjectId};

impl<D: Sql> edaya_school::ports::access::AccountLinks for Store<D> {
    fn linked_account(&self, id: &SubjectId) -> Result<bool> {
        Ok(!self.0.documents("SELECT 'yes' AS doc WHERE EXISTS(SELECT 1 FROM staff_members WHERE doc->>'$.subjectId'=?1)
           OR EXISTS(SELECT 1 FROM teachers WHERE doc->>'$.subjectId'=?1)
           OR EXISTS(SELECT 1 FROM guardians WHERE doc->>'$.subjectId'=?1)
           OR EXISTS(SELECT 1 FROM students WHERE doc->>'$.subjectId'=?1)",&[id.as_str()])?.is_empty())
    }
}
