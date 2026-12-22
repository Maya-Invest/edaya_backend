use crate::Sql;
use edaya_school::domain::{Error, Result, SchoolId};

pub struct Store<D>(pub(crate) D, pub(crate) Option<String>);
impl<D: Sql> Store<D> {
    /// The owner has already bound the id to this opening command. Replies
    /// and notes continue to generate distinct random identifiers.
    pub fn for_thread(db: D, key: &crate::partition::Key) -> Result<Self> {
        let crate::partition::Key::Conversation(_, thread) = key else {
            return Err(Error::Forbidden);
        };
        crate::partition::Partition::open(&db, key)?;
        Ok(Self(db, Some(thread.clone())))
    }
    pub fn open(db: D, school: &SchoolId) -> Result<Self> {
        let store = Self(db, None);
        let owner = store
            .0
            .documents("SELECT school_id AS doc FROM school WHERE slot=1", &[])?;
        if owner.first().map(String::as_str) != Some(school.as_str()) {
            return Err(Error::Forbidden);
        }
        Ok(store)
    }
}
