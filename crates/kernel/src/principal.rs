use crate::{ActorId, SchoolId, SubjectId};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Staff,
    Teacher,
    Guardian,
    Student,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Assurance {
    Standard,
    Verified,
    Strong,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeacherScope {
    pub school_id: SchoolId,
    pub teacher_id: ActorId,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Principal {
    pub subject: SubjectId,
    pub assurance: Assurance,
    pub teacher_scope: Option<TeacherScope>,
}
