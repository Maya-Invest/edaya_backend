use crate::domain::*;
use crate::domain::{
    academics::{academic, teaching},
    timetable::calendar,
};
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Matter {
    pub id: String,
    pub subject_id: AcademicSubjectId,
    pub name: String,
    pub short_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub sequence_order: f64,
    pub progress_weight: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estimated_hours: Option<f64>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ChapterLink {
    pub id: String,
    pub class_subject_id: OfferingId,
    pub subject_matter_id: String,
    pub status: String,
    pub completed_percentage: f64,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub started_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub completed_at: Option<Instant>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub updated_at: Instant,
}
use calendar::LessonSession;
use teaching::ClassSubject;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChapterInput {
    pub id: String,
    pub subject_id: AcademicSubjectId,
    pub name: String,
    pub short_name: Option<String>,
    pub description: Option<String>,
    pub sequence_order: f64,
    pub progress_weight: Option<f64>,
    pub estimated_hours: Option<f64>,
    pub created_at: Option<Instant>,
}
impl ChapterInput {
    pub fn prepare(self, existing: Option<&Matter>, now: Instant) -> Result<Matter> {
        if self.id.trim().is_empty()
            || self.name.trim().is_empty()
            || self.sequence_order <= 0.
            || self.progress_weight.is_some_and(|v| v <= 0.)
            || self.estimated_hours.is_some_and(|v| v <= 0.)
            || self
                .description
                .as_ref()
                .is_some_and(|s| s.trim().is_empty())
        {
            return Err(Error::Invalid("Invalid chapter"));
        }
        if existing.is_some_and(|m| m.subject_id != self.subject_id) {
            return Err(Error::Conflict(
                "SUBJECT_MATTER_IDENTITY_IMMUTABLE",
                "A chapter cannot move to another subject".into(),
            ));
        }
        let short_name = academic::short_name(
            &self.name,
            self.short_name
                .as_deref()
                .or_else(|| existing.map(|m| m.short_name.as_str())),
        )?;
        Ok(Matter {
            id: self.id.trim().into(),
            subject_id: self.subject_id,
            name: self.name.trim().into(),
            short_name,
            description: self.description,
            sequence_order: self.sequence_order,
            progress_weight: self
                .progress_weight
                .or_else(|| existing.map(|r| r.progress_weight))
                .unwrap_or(1.),
            estimated_hours: self.estimated_hours,
            created_at: self.created_at.unwrap_or(now),
        })
    }
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub class_subject_matter_id: String,
    pub lesson_session_id: LessonId,
    pub completed: Option<bool>,
    pub legacy_percentage: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recorded_by_staff_id: Option<ActorId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub recorded_at: Instant,
}
impl ChapterLink {
    pub fn mirror(offering: &OfferingId, chapter: &str, now: Instant) -> Self {
        Self {
            id: format!("csm-{offering}-{chapter}"),
            class_subject_id: offering.clone(),
            subject_matter_id: chapter.into(),
            status: "not_started".into(),
            completed_percentage: 0.,
            updated_at: now,
            started_at: None,
            completed_at: None,
        }
    }
    pub fn refresh(&mut self, events: &[(Instant, Option<bool>)]) {
        self.started_at = events
            .iter()
            .filter(|(_, v)| v.is_some())
            .map(|(t, _)| *t)
            .min();
        self.completed_at = events
            .iter()
            .filter(|(_, v)| *v == Some(true))
            .map(|(t, _)| *t)
            .min();
        let (state, value) = if self.completed_at.is_some() {
            ("completed", 100.)
        } else if self.started_at.is_some() {
            ("in_progress", 50.)
        } else {
            ("not_started", 0.)
        };
        self.status = state.into();
        self.completed_percentage = value;
    }
}
impl ClassSubject {
    pub fn summarize(&mut self, links: &[(ChapterLink, f64)]) {
        self.chapter_count = links.len() as u32;
        self.completed_chapter_count = links
            .iter()
            .filter(|(l, _)| l.status == "completed")
            .count() as u32;
        self.ongoing_chapter_count = links
            .iter()
            .filter(|(l, _)| l.status == "in_progress")
            .count() as u32;
        let total = links.iter().map(|(_, w)| *w).sum::<f64>();
        self.completed_percentage = if total > 0. {
            (links
                .iter()
                .map(|(l, w)| l.completed_percentage * w)
                .sum::<f64>()
                / total)
                .round()
        } else {
            0.
        };
    }
}
#[derive(Deserialize, Serialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Item {
    pub matter_id: String,
    pub completed: bool,
    #[serde(
        default,
        deserialize_with = "nullable_note",
        skip_serializing_if = "Option::is_none"
    )]
    pub notes: Option<Option<String>>,
}
pub(in crate::domain) fn nullable_note<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(d).map(Some)
}
#[derive(Deserialize, Serialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Proposal {
    pub workflow: String,
    pub format_version: u8,
    pub target_id: LessonId,
    #[serde(deserialize_with = "Option::deserialize")]
    pub session_note: Option<String>,
    pub progress: Vec<Item>,
}
#[derive(Deserialize, Serialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Save {
    pub request_id: String,
    pub expected_version: u32,
    pub proposal: Proposal,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Validate {
    pub request_id: String,
    pub lesson_session_ids: Vec<LessonId>,
}
#[derive(Deserialize, Serialize, Clone)]
#[serde(untagged)]
pub enum Payload {
    Save {
        before: Proposal,
        proposal: Proposal,
    },
    Lock {
        snapshot: Proposal,
    },
}
#[derive(Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct History {
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub at: Instant,
    pub subject_id: SubjectId,
    pub action: String,
    pub payload: Payload,
}
#[derive(Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub school_id: SchoolId,
    pub workflow: String,
    pub target_id: LessonId,
    pub version: u32,
    pub locked: bool,
    pub payload: Payload,
    pub history: Vec<History>,
}
impl State {
    pub fn next(
        previous: Option<Self>,
        actor: &Profile,
        now: Instant,
        target_id: LessonId,
        payload: Payload,
        action: &str,
        locked: bool,
    ) -> Self {
        let mut history = previous.map(|p| p.history).unwrap_or_default();
        history.push(History {
            at: now,
            subject_id: actor.subject_id.clone(),
            action: action.into(),
            payload: payload.clone(),
        });
        Self {
            school_id: actor.school_id.clone(),
            workflow: "logbook".into(),
            target_id,
            version: history.len() as u32,
            locked,
            payload,
            history,
        }
    }
}
impl Proposal {
    pub fn validate(&self) -> Result<()> {
        if self.format_version != 2
            || self.workflow != "logbook"
            || self
                .session_note
                .as_ref()
                .is_some_and(|n| n.encode_utf16().count() > 20000)
            || self.progress.len() > 100
            || self.progress.iter().any(|i| {
                i.matter_id.trim().is_empty()
                    || i.notes
                        .as_ref()
                        .and_then(Option::as_ref)
                        .is_some_and(|n| n.encode_utf16().count() > 20000)
            })
        {
            return Err(Error::Invalid("Invalid logbook proposal"));
        }
        Ok(())
    }
    pub fn official(row: &LessonSession, entries: &[Entry]) -> Self {
        let mut progress = entries
            .iter()
            .filter_map(|e| {
                Some(Item {
                    matter_id: e.class_subject_matter_id.clone(),
                    completed: e.completed?,
                    notes: Some(e.notes.clone()),
                })
            })
            .collect::<Vec<_>>();
        progress.sort_by(|a, b| a.matter_id.cmp(&b.matter_id));
        Self {
            workflow: "logbook".into(),
            format_version: 2,
            target_id: row.id.clone(),
            session_note: row.session_note.clone(),
            progress,
        }
    }
    pub fn normalize(&mut self, entries: &[Entry]) -> Result<()> {
        self.progress.sort_by(|a, b| a.matter_id.cmp(&b.matter_id));
        if self
            .progress
            .windows(2)
            .any(|rows| rows[0].matter_id == rows[1].matter_id)
        {
            return Err(Error::Conflict(
                "DUPLICATE_PROGRESS",
                "Each curriculum item may appear only once".into(),
            ));
        }
        for item in &mut self.progress {
            let notes = item.notes.take().unwrap_or_else(|| {
                entries
                    .iter()
                    .find(|e| e.class_subject_matter_id == item.matter_id)
                    .and_then(|e| e.notes.clone())
            });
            item.notes = Some(notes.filter(|v| !v.is_empty()));
        }
        Ok(())
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageQuery {
    pub class_group_id: ClassId,
    pub class_subject_id: OfferingId,
    pub view: String,
    pub cursor: Option<String>,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub id: LessonId,
    pub display_label: String,
    #[serde(serialize_with = "micros")]
    pub starts_at: Instant,
    pub recorded: bool,
}
fn micros<S: serde::Serializer>(at: &Instant, s: S) -> std::result::Result<S::Ok, S::Error> {
    s.serialize_str(&at.to_rfc3339_opts(chrono::SecondsFormat::Micros, true))
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    pub class_group_id: ClassId,
    pub class_subject_id: Option<OfferingId>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Child {
    pub student_id: StudentId,
    pub academic_year_id: YearId,
    pub class_subject_id: OfferingId,
    pub view: String,
}
impl Proposal {
    pub fn clean(&mut self) -> Result<()> {
        fn trimmed(note: &mut Option<String>) {
            if let Some(n) = note {
                *n = n.trim().to_owned()
            }
        }
        trimmed(&mut self.session_note);
        for item in &mut self.progress {
            item.matter_id = item.matter_id.trim().into();
            if let Some(note) = &mut item.notes {
                trimmed(note)
            }
        }
        self.validate()
    }
}
