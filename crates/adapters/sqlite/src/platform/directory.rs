use super::PlatformStore;
use crate::Sql;
use edaya_platform::domain::{Result, SchoolId, SubjectId};

impl<D: Sql> edaya_platform::ports::tenants::Directory for PlatformStore<D> {
    fn candidates(&self, subject: &SubjectId) -> Result<Vec<SchoolId>> {
        self.0.query(
            "SELECT json_quote(school) AS doc FROM membership_index WHERE subject=? ORDER BY rowid",
            &[subject.as_str()],
        )
    }
}
