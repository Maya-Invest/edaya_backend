use super::*;
use catalog::{GradeScale, GradingPolicy};
use std::collections::{BTreeMap, HashSet};
fn nullable<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Option<T>>, D::Error> {
    Option::deserialize(d).map(Some)
}
fn one() -> f64 {
    1.0
}
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Homework,
    Quiz,
    Project,
    Other,
}
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Designation {
    Scored,
    Absent,
    Exempt,
}
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Compliance {
    Met,
    Late,
    Missed,
    Excused,
}
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    Draft,
    Submitted,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub name: String,
    pub size: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Create {
    pub id: String,
    pub class_group_id: ClassId,
    pub class_subject_id: OfferingId,
    pub period_id: String,
    pub title: String,
    pub kind: Category,
    pub max_score: f64,
    #[serde(default = "one")]
    pub coefficient: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lesson_session_id: Option<LessonId>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub starts_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub ends_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub due_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub created_at: Option<Instant>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Sheet {
    pub id: String,
    pub class_group_id: ClassId,
    pub class_subject_id: OfferingId,
    pub period_id: String,
    pub title: String,
    pub kind: Category,
    pub max_score: f64,
    pub coefficient: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lesson_session_id: Option<LessonId>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub starts_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub ends_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub due_at: Option<Instant>,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub completed_at: Option<Instant>,
    pub marks_status: Stage,
    pub marks_revision: u32,
    pub marks_review: Review,
}

#[derive(Default, Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    pub roster_student_ids: Vec<StudentId>,
    pub mark_editor_subject_ids: BTreeMap<String, SubjectId>,
    pub edited_by_subject_ids: Vec<SubjectId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub submitted_by: Option<SubjectId>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub submitted_at: Option<Instant>,
    pub history: Vec<Submission>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Submission {
    pub action: String,
    pub revision: u32,
    pub subject_id: SubjectId,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub at: Instant,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Update {
    pub assessment_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class_subject_id: Option<OfferingId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub description: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_score: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub coefficient: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<Attachment>>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub lesson_session_id: Option<Option<LessonId>>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub starts_at: Option<Option<Instant>>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub ends_at: Option<Option<Instant>>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub due_at: Option<Option<Instant>>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Complete {
    pub assessment_id: String,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub completed_at: Option<Instant>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub kind: String,
    pub value: f64,
    pub maximum: f64,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Mention {
    pub id: String,
    pub code: String,
    pub label: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Calculation {
    pub policy_revision: u32,
    pub scale_id: String,
    pub scale_revision: u32,
    pub maximum: f64,
    pub decimal_places: u8,
    pub rounding_mode: String,
    pub value: f64,
    pub reported_value: f64,
    pub mention: Mention,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Mark {
    pub id: String,
    pub student_id: StudentId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub score: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub designation: Option<Designation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<Compliance>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    pub assessment_id: String,
    pub revision: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original_entry: Option<Entry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub calculation: Option<Calculation>,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_by: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Input {
    pub id: String,
    pub student_id: StudentId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub score: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub designation: Option<Designation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<Compliance>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Single {
    pub request_id: String,
    pub assessment_id: String,
    pub expected_revision: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_grading_revision: Option<u32>,
    pub id: String,
    pub student_id: StudentId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub score: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub designation: Option<Designation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<Compliance>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Batch {
    pub request_id: String,
    pub assessment_id: String,
    pub expected_revision: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_grading_revision: Option<u32>,
    pub results: Vec<Input>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Submit {
    pub request_id: String,
    pub assessment_id: String,
    pub expected_revision: u32,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NewValue {
    #[serde(deserialize_with = "Option::deserialize")]
    pub score: Option<f64>,
    pub designation: Designation,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub status: Option<Option<Compliance>>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub notes: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Values {
    #[serde(deserialize_with = "Option::deserialize")]
    pub score: Option<f64>,
    pub designation: Designation,
    #[serde(deserialize_with = "Option::deserialize")]
    pub status: Option<Compliance>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub notes: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Proposal {
    pub result_id: String,
    pub proposed: NewValue,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    pub request_id: String,
    pub assessment_id: String,
    pub expected_revision: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_grading_revision: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub correction_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_version: Option<u32>,
    pub reason: String,
    pub changes: Vec<Proposal>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub result_id: String,
    pub student_id: StudentId,
    pub revision: u32,
    pub before: Values,
    pub proposed: Values,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Revision {
    pub version: u32,
    pub reason: String,
    pub changes: Vec<Change>,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub at: Instant,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Correction {
    pub id: String,
    pub school_id: SchoolId,
    pub assessment_id: String,
    pub status: String,
    pub version: u32,
    pub base_revision: u32,
    pub base_grading_revision: u32,
    pub author_subject_id: SubjectId,
    pub reason: String,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
    pub changes: Vec<Change>,
    pub revisions: Vec<Revision>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decided_by: Option<SubjectId>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub decided_at: Option<Instant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rejection_reason: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Decide {
    pub request_id: String,
    pub correction_id: String,
    pub expected_version: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Approve,
    Reject,
    Withdraw,
}
impl Action {
    pub fn key(self) -> &'static str {
        match self {
            Self::Approve => "approveAssessmentMarksCorrection",
            Self::Reject => "rejectAssessmentMarksCorrection",
            Self::Withdraw => "withdrawAssessmentMarksCorrection",
        }
    }
    pub fn status(self) -> &'static str {
        match self {
            Self::Approve => "approved",
            Self::Reject => "rejected",
            Self::Withdraw => "withdrawn",
        }
    }
}
pub fn required(raw: &str) -> Result<String> {
    let value = raw.trim();
    if value.is_empty() {
        return Err(Error::Invalid("Required assessment field is empty"));
    }
    Ok(value.to_owned())
}
pub fn conflict(code: &'static str, description: &str) -> Error {
    Error::Conflict(code, description.into())
}
pub fn check_policy(expected: Option<u32>, policy: Option<&GradingPolicy>) -> Result<u32> {
    let revision = policy.map_or(0, |p| p.revision);
    if expected.is_some_and(|v| v != revision) {
        return Err(conflict(
            "GRADING_REVISION_CONFLICT",
            "Reload the grading configuration before entering marks",
        ));
    }
    Ok(revision)
}
impl Create {
    pub fn build(self, now: Instant) -> Result<Sheet> {
        let mut row = Sheet {
            id: required(&self.id)?,
            title: self.title,
            kind: self.kind,
            period_id: required(&self.period_id)?,
            class_group_id: self.class_group_id,
            class_subject_id: self.class_subject_id,
            max_score: self.max_score,
            coefficient: self.coefficient,
            description: self.description,
            attachments: self.attachments,
            starts_at: self.starts_at,
            ends_at: self.ends_at,
            due_at: self.due_at,
            lesson_session_id: self.lesson_session_id,
            created_at: self.created_at.unwrap_or(now),
            completed_at: None,
            marks_status: Stage::Draft,
            marks_revision: 0,
            marks_review: Review::default(),
        };
        row.validate()?;
        Ok(row)
    }
}
impl Sheet {
    fn validate(&mut self) -> Result<()> {
        self.title = required(&self.title)?;
        self.description = self.description.as_deref().map(required).transpose()?;
        for file in &mut self.attachments {
            file.name = required(&file.name)?;
            file.size = required(&file.size)?
        }
        if !self.max_score.is_finite()
            || self.max_score <= 0.0
            || !self.coefficient.is_finite()
            || self.coefficient <= 0.0
        {
            return Err(Error::Invalid("Invalid assessment scoring"));
        }
        let valid = match self.kind {
            Category::Homework => {
                self.due_at.is_some() && self.starts_at.is_none() && self.ends_at.is_none()
            }
            _ => {
                self.due_at.is_none()
                    && match (self.starts_at, self.ends_at) {
                        (Some(start), Some(end)) => end > start,
                        (None, None) => self.lesson_session_id.is_some(),
                        _ => false,
                    }
            }
        };
        if !valid {
            return Err(Error::Invalid("Invalid assessment dates"));
        }
        Ok(())
    }
    pub fn update(&mut self, mut cmd: Update) -> Result<()> {
        self.draft()?;
        if let Some(title) = cmd.title.take() {
            self.title = title
        }
        if let Some(value) = cmd.class_subject_id {
            self.class_subject_id = value
        }
        if let Some(value) = cmd.max_score {
            self.max_score = value
        }
        if let Some(value) = cmd.coefficient {
            self.coefficient = value
        }
        if let Some(value) = cmd.description {
            self.description = value
        }
        if let Some(value) = cmd.lesson_session_id {
            self.lesson_session_id = value
        }
        if let Some(value) = cmd.attachments {
            self.attachments = value
        }
        if let Some(value) = cmd.starts_at {
            self.starts_at = value
        }
        if let Some(value) = cmd.ends_at {
            self.ends_at = value
        }
        if let Some(value) = cmd.due_at {
            self.due_at = value
        }
        self.validate()
    }
    pub fn revision(&self, expected: u32) -> Result<()> {
        if self.marks_revision != expected {
            return Err(conflict(
                "MARKS_REVISION_CONFLICT",
                "The marks sheet changed. Reload it before retrying this edit",
            ));
        }
        Ok(())
    }
    pub fn draft(&self) -> Result<()> {
        if self.marks_status != Stage::Draft {
            return Err(conflict(
                "ASSESSMENT_MARKS_FROZEN",
                "Submitted marks can only change through an approved correction",
            ));
        }
        Ok(())
    }
    pub fn advance(&mut self, count: u32) -> Result<()> {
        self.marks_revision = self
            .marks_revision
            .checked_add(count)
            .ok_or(Error::Storage)?;
        Ok(())
    }
    pub fn edited(&mut self, by: &SubjectId, id: &str) {
        let review = &mut self.marks_review;
        review.mark_editor_subject_ids.insert(id.into(), by.clone());
        review
            .edited_by_subject_ids
            .retain(|s| review.mark_editor_subject_ids.values().any(|v| v == s));
        if !review.edited_by_subject_ids.contains(by) {
            review.edited_by_subject_ids.push(by.clone())
        }
    }
    pub fn submit(
        &mut self,
        by: &SubjectId,
        mut roster: Vec<StudentId>,
        marks: &[Mark],
        now: Instant,
    ) -> Result<()> {
        self.draft()?;
        roster.extend(marks.iter().map(|m| m.student_id.clone()));
        roster.sort_by(|a, b| a.as_str().cmp(b.as_str()));
        roster.dedup();
        if roster.is_empty() {
            return Err(conflict(
                "MARKS_ROSTER_EMPTY",
                "An evaluation must have an eligible roster",
            ));
        }
        if marks
            .iter()
            .map(|m| &m.student_id)
            .collect::<HashSet<_>>()
            .len()
            != marks.len()
        {
            return Err(conflict(
                "MARKS_ROSTER_CHANGED",
                "Reconcile marks with the evaluation roster before submitting",
            ));
        }
        for id in &roster {
            let row = marks
                .iter()
                .find(|m| m.student_id == *id && m.complete())
                .ok_or_else(|| {
                    conflict(
                        "MARKS_INCOMPLETE",
                        "Every student requires a score, absence or exemption",
                    )
                })?;
            row.validate(self)?;
        }
        self.advance(1)?;
        self.marks_status = Stage::Submitted;
        let r = &mut self.marks_review;
        r.roster_student_ids = roster;
        r.submitted_by = Some(by.clone());
        r.submitted_at = Some(now);
        r.history.push(Submission {
            action: "submit".into(),
            subject_id: by.clone(),
            at: now,
            revision: self.marks_revision,
        });
        Ok(())
    }
}
pub fn round(value: f64, scale: Option<&GradeScale>) -> f64 {
    let factor = 10_f64.powi(i32::from(scale.and_then(|s| s.decimal_places).unwrap_or(2)));
    let scaled = value * factor;
    let corrected = scaled + f64::EPSILON * scaled.abs().max(1.0) * 4.0;
    let result = if scale.and_then(|s| s.rounding_mode.as_deref()) == Some("truncate") {
        corrected.trunc()
    } else {
        corrected.round()
    };
    result / factor
}
impl Calculation {
    pub fn describe(value: f64, policy: &GradingPolicy) -> Result<Self> {
        let scale = &policy.scale;
        let reported_value = round(value, Some(scale));
        let range = scale
            .ranges
            .iter()
            .enumerate()
            .find(|(i, r)| {
                reported_value >= r.min_score
                    && (reported_value < r.max_score
                        || (reported_value == r.max_score
                            && (scale.interval_convention.as_deref() == Some("legacy-closed")
                                || *i + 1 == scale.ranges.len())))
            })
            .map(|(_, r)| r)
            .ok_or(Error::Storage)?;
        Ok(Self {
            value,
            reported_value,
            policy_revision: policy.revision,
            scale_id: scale.id.clone(),
            scale_revision: scale.revision.unwrap_or_default(),
            decimal_places: scale.decimal_places.unwrap_or(2),
            rounding_mode: scale
                .rounding_mode
                .clone()
                .unwrap_or_else(|| "nearest".into()),
            maximum: scale.max_score,
            mention: Mention {
                id: range.id.clone().ok_or(Error::Storage)?,
                code: range.letter.clone(),
                label: range
                    .interpretation
                    .clone()
                    .unwrap_or_else(|| range.letter.clone()),
            },
        })
    }
}
impl Mark {
    pub fn complete(&self) -> bool {
        self.score.is_some()
            || matches!(
                self.designation,
                Some(Designation::Absent | Designation::Exempt)
            )
    }
    pub fn validate(&self, sheet: &Sheet) -> Result<()> {
        match (self.designation, self.score) {
            (Some(Designation::Scored), None) => Err(conflict(
                "MARK_SCORE_REQUIRED",
                "A scored mark requires a numeric score",
            )),
            (Some(Designation::Absent | Designation::Exempt), Some(_)) => Err(conflict(
                "MARK_SCORE_NOT_ALLOWED",
                "Absent and exempt marks must not carry a score",
            )),
            (_, Some(v)) if v < 0.0 || !v.is_finite() => Err(Error::Invalid("Invalid score")),
            (_, Some(v)) if v > sheet.max_score => Err(conflict(
                "SCORE_EXCEEDS_MAX_SCORE",
                "score must not exceed assessment maxScore",
            )),
            _ => Ok(()),
        }
    }
    pub fn advance(&mut self) -> Result<()> {
        self.revision = self.revision.checked_add(1).ok_or(Error::Storage)?;
        Ok(())
    }
    pub fn values(&self) -> Values {
        Values {
            score: self.score,
            designation: self.designation.unwrap_or(Designation::Scored),
            notes: self.notes.clone(),
            status: self.status,
        }
    }
    pub fn capture(&mut self, sheet: &Sheet, policy: Option<&GradingPolicy>) -> Result<()> {
        self.validate(sheet)?;
        self.original_entry = self.score.map(|value| Entry {
            kind: "numeric".into(),
            value,
            maximum: sheet.max_score,
        });
        self.calculation = match (&self.original_entry, policy) {
            (Some(entry), Some(policy)) => Some(Calculation::describe(
                entry.value / entry.maximum * policy.scale.max_score,
                policy,
            )?),
            _ => None,
        };
        Ok(())
    }
    pub fn propose(
        &self,
        data: &NewValue,
        sheet: &Sheet,
        policy: Option<&GradingPolicy>,
    ) -> Result<Self> {
        let mut row = self.clone();
        row.notes = data.notes.as_deref().map(required).transpose()?;
        row.status = data.status.unwrap_or(self.status);
        row.designation = Some(data.designation);
        row.score = data.score;
        row.validate(sheet)?;
        if row.score != self.score || row.designation != self.designation {
            row.capture(sheet, policy)?
        }
        if row.values() == self.values() {
            return Err(conflict(
                "MARKS_CORRECTION_UNCHANGED",
                "Each proposal must change a mark",
            ));
        }
        Ok(row)
    }
    pub fn approve(
        &mut self,
        change: &Change,
        sheet: &Sheet,
        policy: Option<&GradingPolicy>,
    ) -> Result<()> {
        if self.revision != change.revision
            || self.values() != change.before
            || self.student_id != change.student_id
            || self.assessment_id != sheet.id
            || self.id != change.result_id
        {
            return Err(conflict(
                "MARKS_REVISION_CONFLICT",
                "A source mark changed. Submit a new correction",
            ));
        }
        let v = &change.proposed;
        *self = self.propose(
            &NewValue {
                score: v.score,
                designation: v.designation,
                notes: v.notes.clone(),
                status: Some(v.status),
            },
            sheet,
            policy,
        )?;
        self.advance()
    }
}
impl Request {
    pub fn clean(&mut self, revise: bool) -> Result<()> {
        request_id(&mut self.request_id)?;
        self.reason = required(&self.reason)?;
        self.assessment_id = required(&self.assessment_id)?;
        if self.expected_version.is_some() != revise
            || self.correction_id.is_some() != revise
            || !(1..=500).contains(&self.changes.len())
        {
            return Err(Error::Invalid("Invalid correction request"));
        }
        for row in &mut self.changes {
            row.result_id = required(&row.result_id)?;
            row.proposed.notes = row.proposed.notes.as_deref().map(required).transpose()?;
        }
        Ok(())
    }
}
impl Correction {
    pub fn pending(&self, version: u32) -> Result<()> {
        if self.version != version {
            return Err(conflict(
                "MARKS_CORRECTION_VERSION_CONFLICT",
                "The correction changed. Reload it",
            ));
        }
        if self.status != "pending" {
            return Err(conflict(
                "MARKS_CORRECTION_NOT_PENDING",
                "This correction has already been resolved",
            ));
        }
        Ok(())
    }
    pub fn revise(
        &mut self,
        reason: String,
        changes: Vec<Change>,
        base_revision: u32,
        base_grading_revision: u32,
        now: Instant,
    ) -> Result<()> {
        self.revisions.push(Revision {
            version: self.version,
            reason: std::mem::replace(&mut self.reason, reason),
            changes: std::mem::replace(&mut self.changes, changes),
            at: now,
        });
        self.base_revision = base_revision;
        self.base_grading_revision = base_grading_revision;
        self.version = self.version.checked_add(1).ok_or(Error::Storage)?;
        Ok(())
    }
    pub fn decide(
        &mut self,
        action: Action,
        by: SubjectId,
        reason: Option<String>,
        now: Instant,
    ) -> Result<()> {
        self.version = self.version.checked_add(1).ok_or(Error::Storage)?;
        self.status = action.status().into();
        self.decided_by = Some(by);
        self.decided_at = Some(now);
        self.rejection_reason = reason;
        Ok(())
    }
}
pub fn competition(mut values: Vec<(String, f64)>) -> BTreeMap<String, (usize, usize)> {
    values.sort_by(|a, b| b.1.total_cmp(&a.1));
    let count = values.len();
    let mut rank = 0;
    let mut previous = None;
    values
        .into_iter()
        .enumerate()
        .map(|(i, (id, v))| {
            if previous != Some(v) {
                rank = i + 1;
                previous = Some(v)
            }
            (id, (rank, count))
        })
        .collect()
}
pub fn rankings(sheet: &Sheet, rows: &[Mark]) -> BTreeMap<String, (usize, usize)> {
    let mut groups = BTreeMap::new();
    if sheet.marks_status != Stage::Submitted {
        return BTreeMap::new();
    }
    for row in rows {
        if row.assessment_id != sheet.id
            || !sheet
                .marks_review
                .roster_student_ids
                .contains(&row.student_id)
            || matches!(
                row.designation,
                Some(Designation::Absent | Designation::Exempt)
            )
        {
            continue;
        }
        let Some(score) = row.score else { continue };
        let key = row
            .calculation
            .as_ref()
            .map(|c| (&c.scale_id, c.scale_revision, c.policy_revision));
        let value = row
            .calculation
            .as_ref()
            .map_or_else(|| round(score, None), |c| c.reported_value);
        groups
            .entry(key)
            .or_insert_with(Vec::new)
            .push((row.id.clone(), value));
    }
    groups.into_values().flat_map(competition).collect()
}
pub fn average(rows: &[(&Sheet, &Mark)], policy: Option<&GradingPolicy>) -> Option<f64> {
    if policy.is_some_and(|p| p.status.as_deref() != Some("completed")) {
        return None;
    }
    let mut weight = 0.0;
    let mut total = 0.0;
    for &(sheet, mark) in rows {
        if let Some(p) = policy
            && mark
                .calculation
                .as_ref()
                .is_some_and(|c| c.policy_revision != p.revision)
        {
            return None;
        }
        if sheet.marks_status != Stage::Submitted
            || matches!(
                mark.designation,
                Some(Designation::Absent | Designation::Exempt)
            )
        {
            continue;
        }
        let Some(score) = mark.score else { continue };
        let normalized = if let Some(p) = policy {
            mark.original_entry
                .as_ref()
                .map_or(score / sheet.max_score, |e| e.value / e.maximum)
                * p.scale.max_score
        } else {
            score / sheet.max_score * 20.0
        };
        total += normalized * sheet.coefficient;
        weight += sheet.coefficient;
    }
    (weight > 0.0).then(|| total / weight)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ties_skip_the_next_rank() {
        let rows = competition(vec![
            ("a".into(), 12.0),
            ("b".into(), 15.0),
            ("c".into(), 15.0),
        ]);
        assert_eq!(rows["b"], (1, 3));
        assert_eq!(rows["c"], (1, 3));
        assert_eq!(rows["a"], (3, 3));
    }
    #[test]
    fn rounding_handles_decimal_boundaries() {
        assert_eq!(round(1.005, None), 1.01);
        assert_eq!(round(1.00499, None), 1.0);
    }
}
