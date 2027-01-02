use crate::domain::*;
use crate::domain::{read_models::home, school_life::attendance};
use chrono::NaiveDate;
use chrono_tz::Tz;
use home::Event;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    #[default]
    Pending,
    Completed,
    Cancelled,
}
impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LessonSession {
    pub id: LessonId,
    pub school_id: SchoolId,
    pub class_group_id: ClassId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub schedule_id: Option<String>,
    #[serde(default)]
    pub timetable_generated: bool,
    #[serde(default)]
    pub timetable_teacher_ids: Vec<ActorId>,
    pub class_subject_id: OfferingId,
    #[serde(default)]
    pub status: Status,
    #[serde(default)]
    pub is_exception: bool,
    #[serde(serialize_with = "serialize_instant")]
    pub starts_at: Instant,
    #[serde(serialize_with = "serialize_instant")]
    pub ends_at: Instant,
    pub display_label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_note: Option<String>,
    #[serde(serialize_with = "serialize_instant")]
    pub created_at: Instant,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Edit {
    pub lesson_session_id: LessonId,
    pub display_label: Option<String>,
    pub class_subject_id: Option<OfferingId>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Reschedule {
    pub lesson_session_id: Option<LessonId>,
    pub starts_at: Instant,
    pub ends_at: Instant,
}
pub enum Change {
    Cancel(LessonId),
    Edit(Edit),
    Reschedule(Reschedule),
}
impl Change {
    pub fn lesson_id(&self) -> Result<&LessonId> {
        match self {
            Self::Cancel(id) => Ok(id),
            Self::Edit(q) => Ok(&q.lesson_session_id),
            Self::Reschedule(q) => q.lesson_session_id.as_ref().ok_or_else(|| {
                Error::Conflict(
                    "INVALID_OCCURRENCE_TARGET",
                    "rescheduleOccurrence requires lessonSessionId".into(),
                )
            }),
        }
    }
}
impl LessonSession {
    pub fn revise(&self, command: Change) -> Result<Self> {
        if self.id != *command.lesson_id()? {
            return Err(Error::Forbidden);
        }
        let mut next = self.clone();
        match command {
            Change::Cancel(_) => {
                if self.status == Status::Completed {
                    return Err(Error::Conflict(
                        "OCCURRENCE_IMMUTABLE",
                        format!(
                            "Lesson session {} is completed and cannot be cancelled",
                            self.id
                        ),
                    ));
                }
                if self.status != Status::Cancelled {
                    next.status = Status::Cancelled;
                    next.is_exception = true;
                }
            }
            Change::Edit(q) => {
                if let Some(label) = q.display_label {
                    next.display_label = label.trim().to_string();
                    if next.display_label.is_empty() {
                        return Err(Error::Invalid("Invalid lesson label"));
                    }
                }
                if let Some(id) = q.class_subject_id {
                    next.class_subject_id = id;
                }
            }
            Change::Reschedule(q) => {
                if self.status != Status::Pending {
                    return Err(Error::Conflict(
                        "OCCURRENCE_IMMUTABLE",
                        format!(
                            "Lesson session {} cannot be rescheduled while {}",
                            self.id,
                            self.status.label()
                        ),
                    ));
                }
                if q.ends_at <= q.starts_at {
                    return Err(Error::Invalid("Lesson must end after its start"));
                }
                next.starts_at = q.starts_at;
                next.ends_at = q.ends_at;
                next.is_exception = true;
            }
        }
        Ok(next)
    }
    pub fn event(&self) -> Event {
        Event {
            id: self.id.to_string(),
            kind: "lesson".into(),
            class_group_id: self.class_group_id.clone(),
            class_subject_id: Some(self.class_subject_id.clone()),
            title: self.display_label.clone(),
            subject_label: Some(self.display_label.clone()),
            teacher_name: None,
            timetable_teacher_ids: self.timetable_teacher_ids.clone(),
            starts_at: self.starts_at,
            ends_at: self.ends_at,
            status: Some(self.status.label().into()),
            lesson_session_id: Some(self.id.clone()),
            assessment_id: None,
            room: None,
        }
    }
}

#[derive(Deserialize, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dates {
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
}
impl Dates {
    pub fn utc(&self) -> Result<(Instant, Instant)> {
        let midnight = |day: NaiveDate| {
            day.and_hms_opt(0, 0, 0)
                .map(|t| t.and_utc())
                .ok_or(Error::Invalid("Invalid date"))
        };
        Ok((
            midnight(self.start_date)?,
            midnight(
                self.end_date
                    .succ_opt()
                    .ok_or(Error::Invalid("Invalid end date"))?,
            )?,
        ))
    }
    pub fn history(self, year: &AcademicYear, zone: &str, now: Instant) -> Result<History> {
        if !(0..=30).contains(&(self.end_date - self.start_date).num_days()) {
            return Err(Error::Conflict(
                "INVALID_HISTORY_RANGE",
                "History windows must be at most 31 days".into(),
            ));
        }
        let tz = zone
            .parse::<Tz>()
            .map_err(|_| Error::Invalid("Invalid school time zone"))?;
        let start_date = self.start_date.max(year.start_date.date_naive());
        let end_date = self
            .end_date
            .min(year.end_date.date_naive())
            .min(now.with_timezone(&tz).date_naive());
        Ok(History {
            dates: Dates {
                start_date,
                end_date,
            },
            time_zone: zone.into(),
            has_more: end_date >= start_date && start_date > year.start_date.date_naive(),
            entries: vec![],
        })
    }
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct History {
    #[serde(flatten)]
    pub dates: Dates,
    pub time_zone: String,
    pub has_more: bool,
    pub entries: Vec<HistoryEntry>,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub status: attendance::Mark,
    pub justification_status: String,
    pub reason: Option<String>,
}
#[derive(Serialize)]
#[serde(untagged)]
pub enum Occurrence {
    Timetable(Box<Event>),
    #[serde(rename_all = "camelCase")]
    Daily {
        id: String,
        kind: &'static str,
        title: &'static str,
        #[serde(serialize_with = "serialize_instant")]
        starts_at: Instant,
        #[serde(serialize_with = "serialize_instant")]
        ends_at: Instant,
    },
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    #[serde(flatten)]
    pub event: Occurrence,
    pub attendance: Option<Summary>,
    pub attendance_complete: Option<bool>,
    pub logbook_complete: Option<bool>,
}
impl Occurrence {
    fn key(&self) -> (std::cmp::Reverse<Instant>, &str) {
        match self {
            Self::Timetable(e) => (std::cmp::Reverse(e.starts_at), &e.id),
            Self::Daily { id, starts_at, .. } => (std::cmp::Reverse(*starts_at), id),
        }
    }
}
impl History {
    pub fn ordered(mut self) -> Self {
        self.entries
            .sort_by(|a, b| a.event.key().cmp(&b.event.key()));
        self
    }
}
