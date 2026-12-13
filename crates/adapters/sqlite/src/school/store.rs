use crate::Sql;
use edaya_school::domain::{Error, Result, SchoolId};

pub struct Store<D>(pub(crate) D);
impl<D: Sql> Store<D> {
    pub fn open(db: D, school: &SchoolId) -> Result<Self> {
        let store = Self(db);
        let owner = store
            .0
            .documents("SELECT school_id AS doc FROM school WHERE slot=1", &[])?;
        if owner.first().map(String::as_str) != Some(school.as_str()) {
            return Err(Error::Forbidden);
        }
        Ok(store)
    }
}
