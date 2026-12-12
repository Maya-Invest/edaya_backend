//! The school sends ordered changes. The platform only keeps the detail
//! needed for authorized delivery inspection and operator diagnostics.
use super::*;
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
pub enum Source {
    Document(String),
    Grading(GradeId, YearId),
}
impl Source {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Document(_) => "document.render",
            Self::Grading(..) => "grading.recalculate",
        }
    }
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
    pub locale: Option<communications::Locale>,
    pub version: u64,
}
