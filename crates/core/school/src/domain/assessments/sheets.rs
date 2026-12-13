use super::*;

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
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub starts_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub ends_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub due_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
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
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub starts_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub ends_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub due_at: Option<Instant>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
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
        serialize_with = "crate::domain::people::optional_instant"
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
    #[serde(serialize_with = "crate::domain::serialize_instant")]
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
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub completed_at: Option<Instant>,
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
