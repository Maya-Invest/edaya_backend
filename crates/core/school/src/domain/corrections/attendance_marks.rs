use super::*;

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct MarkPayload {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original: Option<Record>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<Record>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proposal: Option<AttendanceProposal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous: Option<Record>,
    pub teacher_explanation: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub occurred_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub departed_at: Option<Instant>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::domain::school_life::logbook::nullable_note"
    )]
    pub reason: Option<Option<String>>,
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct MarkEvent {
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub at: Instant,
    pub subject_id: SubjectId,
    pub action: String,
    pub payload: MarkPayload,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Search {
    pub workflow: Option<String>,
    pub status: Option<String>,
    pub class_group_id: Option<ClassId>,
    pub period_id: Option<String>,
    pub teacher_subject_id: Option<SubjectId>,
    pub student_id: Option<StudentId>,
    pub search: Option<String>,
    pub from: Option<Instant>,
    pub to: Option<Instant>,
    pub offset: Option<usize>,
    pub limit: Option<usize>,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Checkpoint {
    pub request_id: String,
    pub record_id: String,
    pub expected_version: u32,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub occurred_at: Instant,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EditMark {
    pub request_id: String,
    pub record_id: String,
    pub expected_version: u32,
    pub status: Mark,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::domain::school_life::logbook::nullable_note"
    )]
    pub notes: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::domain::school_life::logbook::nullable_note"
    )]
    pub reason: Option<Option<String>>,
}
impl EditMark {
    pub fn clean(&mut self) -> Result<()> {
        request_id(&mut self.request_id)?;
        if let Some(note) = &mut self.notes {
            text(note)?
        }
        if let Some(reason) = &mut self.reason {
            text(reason)?
        }
        Ok(())
    }
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct MarkResult {
    pub version: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub record: Option<Record>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub departed_at: Option<Instant>,
}
