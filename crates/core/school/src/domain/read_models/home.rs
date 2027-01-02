use crate::domain::*;
use chrono::NaiveDate;
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Today {
    pub student_id: StudentId,
    pub academic_year_id: YearId,
    pub class_group_id: Option<ClassId>,
    pub day: NaiveDate,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Schedule {
    pub student_id: StudentId,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
}
#[derive(Deserialize, Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Cards {
    pub absent: u64,
    pub late: u64,
    pub overdue: u64,
    pub balance: u64,
    pub due_date: Option<String>,
    pub reports: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub marks: Option<u64>,
    pub unread: u64,
    pub photo: Option<String>,
    pub documents: u64,
    pub progress: Option<u32>,
    pub surveys: u64,
}
#[derive(Deserialize, Serialize)]
pub struct Highlights {
    pub attendance: BTreeMap<String, String>,
    pub cards: Cards,
    pub unavailable: Vec<String>,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub id: String,
    pub kind: String,
    pub class_group_id: ClassId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class_subject_id: Option<OfferingId>,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject_label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub teacher_name: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub timetable_teacher_ids: Vec<ActorId>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub starts_at: Instant,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub ends_at: Instant,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lesson_session_id: Option<LessonId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assessment_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<String>,
}
