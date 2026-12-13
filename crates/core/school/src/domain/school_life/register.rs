use crate::domain::school_life::attendance;
use crate::domain::*;
use attendance::Mark;
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Justification {
    pub student_id: StudentId,
    pub attendance_id: String,
    pub reason: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    pub student_id: StudentId,
    pub attendance_id: Option<String>,
    pub lesson_session_id: Option<LessonId>,
    pub assessment_id: Option<String>,
    pub decision: String,
    pub reason: String,
    #[serde(
        default,
        deserialize_with = "crate::domain::school_life::logbook::nullable_note"
    )]
    pub notes: Option<Option<String>>,
}
impl Review {
    pub fn sheet(&self) -> Result<SheetId> {
        let name = match (
            &self.attendance_id,
            &self.lesson_session_id,
            &self.assessment_id,
        ) {
            (Some(id), None, None) if !id.trim().is_empty() => {
                if id.starts_with("daily:") {
                    id.clone()
                } else {
                    format!("daily:{id}")
                }
            }
            (None, Some(id), None) => format!("lesson:{id}"),
            _ => {
                return Err(Error::Conflict(
                    "ATTENDANCE_ANCHOR_REQUIRED",
                    "Select exactly one lesson or daily attendance call".into(),
                ));
            }
        };
        SheetId::new(&name)
    }
    pub fn apply(self, row: &mut attendance::Record, by: &ActorId, now: Instant) -> Result<()> {
        if self.student_id != row.entry.student_id || self.sheet()? != row.sheet_id {
            return Err(Error::Forbidden);
        }
        if !matches!(self.decision.as_str(), "excused" | "rejected") {
            return Err(Error::Invalid("Invalid decision"));
        }
        if matches!(row.justification_status.as_str(), "excused" | "rejected") {
            return Err(Error::Conflict(
                "JUSTIFICATION_ALREADY_REVIEWED",
                "Attendance justification has already been reviewed".into(),
            ));
        }
        if row.entry.status != Mark::Absent {
            return Err(Error::Conflict(
                "JUSTIFICATION_ABSENCE_REQUIRED",
                "Only an absent attendance record may receive a justification decision".into(),
            ));
        }
        if self.reason.trim().is_empty() {
            return Err(Error::Conflict(
                "JUSTIFICATION_REASON_REQUIRED",
                "reason is required for an attendance justification decision".into(),
            ));
        }
        row.justification_status = self.decision;
        row.review.reason = Some(self.reason.trim().into());
        row.review.justified_by_staff_id = Some(by.clone());
        row.review.justified_at = Some(now);
        row.updated_at = now;
        if let Some(notes) = self.notes {
            row.entry.notes = notes.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
        }
        Ok(())
    }
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub id: String,
    pub date: String,
    pub time: Option<String>,
    pub label: Option<String>,
    pub event_kind: String,
    pub status: Mark,
}
#[derive(Deserialize)]
pub struct History {
    pub items: Vec<Event>,
    pub present: u32,
    pub absent: u32,
    pub late: u32,
}
pub struct Page {
    pub student: StudentId,
    pub limit: usize,
    pub after: Option<(String, String)>,
}
