//! Ownership decisions and transfer messages shared by the school and platform.
use crate::{Instant, SchoolId, SubjectId};
use serde::{Deserialize, Serialize};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    pub id: String,
    pub version: u32,
    pub school_id: Option<SchoolId>,
    pub school_name: String,
    pub kind: &'static str,
    pub channel: &'static str,
    pub value: String,
    pub masked_contact: String,
    pub expires_at: i64,
    pub accepted_subject_id: Option<SubjectId>,
    pub privileged: bool,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Acceptance {
    pub id: String,
    pub request_id: String,
    pub subject_id: SubjectId,
    pub version: u32,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Transfer {
    pub command: Acceptance,
    pub school: SchoolId,
    pub outgoing: SubjectId,
    pub email: String,
    pub retain: bool,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub started: Instant,
}

#[derive(Serialize, Deserialize, PartialEq, Copy, Clone)]
#[serde(rename_all = "lowercase")]
pub enum Decision {
    Accepted,
    Inactive,
    Unavailable,
}

impl Decision {
    pub fn check(self) -> crate::Result<()> {
        match self {
            Self::Accepted => Ok(()),
            Self::Inactive => Err(crate::Error::Conflict(
                "TRANSFER_MEMBERSHIP_INACTIVE",
                "Recipient membership must be resolved before accepting ownership".into(),
            )),
            Self::Unavailable => Err(crate::Error::Conflict(
                "INVITATION_UNAVAILABLE",
                "Invitation is unavailable".into(),
            )),
        }
    }
}
