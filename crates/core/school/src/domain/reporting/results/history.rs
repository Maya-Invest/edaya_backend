use super::*;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SubjectQuery {
    pub student_id: StudentId,
    pub period_id: String,
    pub subject_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub focus_mark_id: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OccurrenceQuery {
    pub student_id: StudentId,
    pub academic_year_id: YearId,
    pub occurrence_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HistoryItem {
    pub id: String,
    pub assessment_id: String,
    pub class_group_id: ClassId,
    pub title: String,
    pub subject: String,
    pub date: String,
    #[serde(deserialize_with = "Option::deserialize")]
    pub score: Option<f64>,
    pub coefficient: f64,
    pub out_of: f64,
    pub kind: assessments::Category,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SubjectTotals {
    pub subject: String,
    pub total: u32,
    pub graded: u32,
    #[serde(deserialize_with = "Option::deserialize")]
    pub average: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct History {
    pub total: u32,
    pub graded: u32,
    #[serde(deserialize_with = "Option::deserialize")]
    pub average: Option<f64>,
    pub subjects: Vec<SubjectTotals>,
    pub items: Vec<HistoryItem>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SourceMark {
    pub result_id: String,
    pub assessment_id: String,
    pub revision: u32,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SourceSheet {
    pub assessment_id: String,
    pub revision: u32,
}
