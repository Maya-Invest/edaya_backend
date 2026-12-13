//! Requests and replies for a scoped support visit.
use crate::{ActorId, SchoolId, SubjectId};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq)]
pub enum Action {
    #[serde(rename = "school.summary")]
    Summary,
    #[serde(rename = "school.structure")]
    Structure,
    #[serde(rename = "school.onboarding")]
    Onboarding,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manager {
    pub subject: SubjectId,
    pub school_id: SchoolId,
    pub staff_id: ActorId,
    pub configure: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Structure {
    pub academic_years: u64,
    pub grade_levels: u64,
    pub class_groups: u64,
}

#[derive(Serialize, Deserialize)]
pub struct Onboarding {
    pub completed: bool,
    pub step: u8,
}

#[derive(Serialize, Deserialize)]
pub enum View {
    Summary,
    Structure(Structure),
    Onboarding(Onboarding),
}

#[derive(Serialize, Deserialize)]
pub struct Permit {
    pub school: SchoolId,
    pub owner: SubjectId,
    pub action: Action,
}
