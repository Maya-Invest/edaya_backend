use crate::domain::*;
use chrono::NaiveDate;
use std::collections::HashSet;

fn date<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<NaiveDate, D::Error> {
    let raw = String::deserialize(d)?;
    raw.parse::<NaiveDate>()
        .or_else(|_| raw.parse::<Instant>().map(|t| t.date_naive()))
        .map_err(serde::de::Error::custom)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "lowercase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Occurrence {
    Daily {
        class_group_id: ClassId,
        #[serde(deserialize_with = "date")]
        date: NaiveDate,
    },
    Lesson {
        lesson_session_id: LessonId,
    },
}
impl Occurrence {
    pub fn key(&self) -> Result<SheetId> {
        SheetId::new(&match self {
            Self::Daily {
                class_group_id,
                date,
            } => format!("daily:{class_group_id}:{date}"),
            Self::Lesson { lesson_session_id } => format!("lesson:{lesson_session_id}"),
        })
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Lesson {
    pub id: LessonId,
    pub subject_id: AcademicSubjectId,
    pub class_group_id: ClassId,
    pub class_subject_id: OfferingId,
    #[serde(default)]
    pub timetable_teacher_ids: Vec<ActorId>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub starts_at: Instant,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mark {
    Present,
    Absent,
    Late,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Entry {
    pub student_id: StudentId,
    pub status: Mark,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub teacher_explanation: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Submit {
    pub request_id: String,
    pub expected_version: u32,
    pub occurrence: Occurrence,
    pub entries: Vec<Entry>,
}
impl Submit {
    pub fn normalize(&mut self) -> Result<()> {
        self.request_id = self.request_id.trim().into();
        if self.request_id.is_empty()
            || self.request_id.encode_utf16().count() > 200
            || self.entries.len() > 500
        {
            return Err(Error::Invalid("Invalid attendance command"));
        }
        for e in &mut self.entries {
            for v in [&mut e.notes, &mut e.teacher_explanation]
                .into_iter()
                .flatten()
            {
                *v = v.trim().into();
                if v.encode_utf16().count() > 20000 {
                    return Err(Error::Invalid("Attendance text too long"));
                }
            }
        }
        Ok(())
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    DraftSaved,
    Submitted,
}
impl Action {
    pub fn command(&self) -> &'static str {
        match self {
            Self::DraftSaved => "saveAttendanceDraft",
            Self::Submitted => "submitAttendance",
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub entries: Vec<Entry>,
    pub roster_student_ids: Vec<StudentId>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub at: Instant,
    pub subject_id: SubjectId,
    pub action: Action,
    pub payload: Snapshot,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SheetKind {
    Daily,
    Lesson,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "status",
    rename_all = "lowercase",
    rename_all_fields = "camelCase"
)]
pub enum State {
    Draft,
    Submitted {
        #[serde(serialize_with = "crate::domain::serialize_instant")]
        submitted_at: Instant,
        submitted_by: ActorId,
    },
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sheet {
    pub id: SheetId,
    pub school_id: SchoolId,
    pub class_group_id: ClassId,
    pub kind: SheetKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lesson_session_id: Option<LessonId>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub date: Instant,
    #[serde(flatten)]
    pub state: State,
    pub version: u32,
    pub draft_entries: Vec<Entry>,
    pub roster_student_ids: Vec<StudentId>,
    pub history: Vec<Event>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub updated_at: Instant,
}

impl Sheet {
    pub fn submitted(&self) -> bool {
        matches!(self.state, State::Submitted { .. })
    }

    pub fn fresh(
        class: &Class,
        occurrence: &Occurrence,
        at: Instant,
        now: Instant,
    ) -> Result<Self> {
        let (kind, lesson_session_id) = match occurrence {
            Occurrence::Daily { .. } => (SheetKind::Daily, None),
            Occurrence::Lesson { lesson_session_id } => {
                (SheetKind::Lesson, Some(lesson_session_id.clone()))
            }
        };
        Ok(Self {
            id: occurrence.key()?,
            school_id: class.school_id.clone(),
            class_group_id: class.id.clone(),
            kind,
            lesson_session_id,
            date: at.date_naive().and_time(chrono::NaiveTime::MIN).and_utc(),
            state: State::Draft,
            version: 0,
            draft_entries: vec![],
            roster_student_ids: vec![],
            history: vec![],
            created_at: now,
            updated_at: now,
        })
    }

    pub fn roster(&self, mut live: Vec<StudentId>) -> Vec<StudentId> {
        if self.submitted() {
            return self.roster_student_ids.clone();
        }
        for e in &self.draft_entries {
            if !live.contains(&e.student_id) {
                live.push(e.student_id.clone());
            }
        }
        live
    }

    pub fn apply(
        &mut self,
        action: Action,
        cmd: &Submit,
        profile: &Profile,
        now: Instant,
        live: Vec<StudentId>,
    ) -> Result<()> {
        if self.submitted() {
            return Err(Error::Conflict(
                "CORRECTION_REQUIRED",
                "Attendance has been submitted; request a correction or record an arrival".into(),
            ));
        }
        if self.version != cmd.expected_version {
            return Err(Error::Conflict(
                "ATTENDANCE_VERSION_CONFLICT",
                "The attendance call changed; synchronize before submitting".into(),
            ));
        }
        let roster = self.roster(live);
        let mut unique = HashSet::new();
        for e in &cmd.entries {
            if !unique.insert(&e.student_id) {
                return Err(Error::Conflict(
                    "DUPLICATE_ATTENDANCE",
                    "Each student may appear only once".into(),
                ));
            }
            if !roster.contains(&e.student_id) {
                return Err(Error::Forbidden);
            }
        }
        let mut entries = self.draft_entries.clone();
        for entry in &cmd.entries {
            if let Some(prior) = entries
                .iter_mut()
                .find(|p| p.student_id == entry.student_id)
            {
                *prior = entry.clone();
            } else {
                entries.push(entry.clone());
            }
        }
        if roster.len() > 500 {
            return Err(Error::Invalid("Attendance roster too large"));
        }
        if action == Action::Submitted && (roster.is_empty() || entries.len() != roster.len()) {
            return Err(Error::Conflict(
                "ATTENDANCE_INCOMPLETE",
                "Record every student before finishing attendance".into(),
            ));
        }
        self.version = self.version.checked_add(1).ok_or(Error::Storage)?;
        self.updated_at = now;
        self.history.push(Event {
            at: now,
            subject_id: profile.subject_id.clone(),
            action,
            payload: Snapshot {
                entries: entries.clone(),
                roster_student_ids: roster.clone(),
            },
        });
        self.draft_entries = entries;
        self.roster_student_ids = roster;
        if action == Action::Submitted {
            self.state = State::Submitted {
                submitted_at: now,
                submitted_by: profile.actor_id.clone(),
            };
        }
        Ok(())
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub id: String,
    pub school_id: SchoolId,
    pub sheet_id: SheetId,
    #[serde(flatten)]
    pub entry: Entry,
    pub justification_status: String,
    pub created_by: ActorId,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub updated_at: Instant,
    #[serde(flatten)]
    pub review: Review,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub departed_at: Option<Instant>,
    #[serde(default, skip_serializing_if = "unversioned")]
    pub workflow_version: u32,
}
fn unversioned(v: &u32) -> bool {
    *v == 0
}
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub justified_at: Option<Instant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub justified_by_staff_id: Option<ActorId>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub corrected_at: Option<Instant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub corrected_by_staff_id: Option<ActorId>,
}
impl Record {
    pub fn correct(&mut self, status: Mark, notes: Option<String>, actor: &ActorId, now: Instant) {
        if status != self.entry.status {
            self.justification_status = "none".into();
            self.review = Review::default();
        }
        self.entry.status = status;
        self.entry.notes = notes;
        self.review.corrected_at = Some(now);
        self.review.corrected_by_staff_id = Some(actor.clone());
        self.updated_at = now;
    }
}
