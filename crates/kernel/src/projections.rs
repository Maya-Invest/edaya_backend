//! The school sends ordered changes. The platform only keeps the detail
//! needed for authorized delivery inspection and operator diagnostics.
use crate::{Error, Result, SchoolId, SubjectId, contact::Language, delivery};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub enum Change {
    Membership(SubjectId),
    Delivery(Box<delivery::Delivery>),
    Usage(chrono::NaiveDate),
    Failed(Fault),
    Resolved(String),
}

#[derive(Serialize, Deserialize)]
pub struct Fault {
    pub id: String,
    pub kind: String,
    pub failure_code: String,
    pub attempts: u32,
}

#[derive(Serialize, Deserialize)]
pub struct Batch {
    pub school: SchoolId,
    pub through: u64,
    pub changes: Vec<Change>,
}

#[derive(Serialize, Deserialize)]
pub struct Ticket {
    pub school: SchoolId,
    pub id: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LanguageChange {
    pub account_id: SubjectId,
    #[serde(deserialize_with = "Option::deserialize")]
    pub locale: Option<Language>,
    pub version: u64,
}

pub trait LanguageStore {
    fn save_language(&self, change: &LanguageChange) -> Result<()>;
}

pub fn language(
    repo: &impl LanguageStore,
    subject: &SubjectId,
    change: LanguageChange,
) -> Result<()> {
    if subject != &change.account_id || !(1..=9_007_199_254_740_991).contains(&change.version) {
        return Err(Error::Forbidden);
    }
    repo.save_language(&change)
}
