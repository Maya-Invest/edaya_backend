//! Reservation and invitation messages crossing the school boundary.
pub mod claims;
use crate::{ActorId, Error, Result, SchoolId, SubjectId};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize, Clone)]
pub struct Admission {
    pub id: String,
    pub school: SchoolId,
    pub actor: ActorId,
    pub subject: SubjectId,
    pub email: Option<String>,
    pub invitation: Option<String>,
    pub digest: String,
    pub existing: bool,
}

pub struct Sealed {
    pub digest: String,
    pub envelope: String,
}

pub trait Vault {
    fn seal(&self, id: &str) -> Result<Sealed>;
    fn open(&self, id: &str, envelope: &str) -> Result<String>;
    fn digest(&self, token: &str) -> Result<String>;
}

pub fn conflict(code: &'static str) -> Error {
    Error::Conflict(code, code.replace('_', " ").to_lowercase())
}

pub fn replay_conflict() -> Error {
    Error::Conflict(
        "COMMAND_REPLAY_CONFLICT",
        "Request identity was already used with different input".into(),
    )
}
