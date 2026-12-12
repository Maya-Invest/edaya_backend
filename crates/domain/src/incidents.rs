use super::*;

fn nullable<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Option<T>>, D::Error> {
    Option::deserialize(d).map(Some)
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Positive,
    MinorInfraction,
    MajorInfraction,
    Emergency,
}
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Subject,
    Witness,
    Victim,
}
#[derive(Serialize, Deserialize, Clone, Copy, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ActionKind {
    #[default]
    Sanction,
    Reward,
}
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ActionStatus {
    Active,
    Completed,
    Cancelled,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub id: String,
    pub school_id: SchoolId,
    pub title: String,
    pub description: String,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub date: Instant,
    pub kind: Category,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class_group_id: Option<ClassId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lesson_session_id: Option<LessonId>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub created_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub updated_at: Option<Instant>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Incident {
    pub id: String,
    pub school_id: SchoolId,
    pub title: String,
    pub description: String,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub date: Instant,
    pub kind: Category,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class_group_id: Option<ClassId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lesson_session_id: Option<LessonId>,
    pub reporter_id: ActorId,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolution_notes: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub resolved_at: Option<Instant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolved_by_staff_id: Option<ActorId>,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub updated_at: Instant,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Update {
    pub incident_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<Category>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub date: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub lesson_session_id: Option<Option<LessonId>>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Linked {
    pub id: String,
    pub student_id: StudentId,
    pub role: Role,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub notes: Option<Option<String>>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub created_at: Option<Instant>,
    pub incident_id: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Participant {
    pub id: String,
    pub student_id: StudentId,
    pub role: Role,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub notes: Option<Option<String>>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub created_at: Option<Instant>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Involvement {
    pub id: String,
    pub incident_id: String,
    pub student_id: StudentId,
    pub role: Role,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Configure {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_name: Option<String>,
    #[serde(default)]
    pub kind: ActionKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub severity: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_duration_days: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub created_at: Option<Instant>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DisciplinaryAction {
    pub id: String,
    pub name: String,
    pub short_name: String,
    #[serde(default)]
    pub kind: ActionKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub severity: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_duration_days: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
    pub school_id: SchoolId,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Assign {
    pub id: String,
    pub student_id: StudentId,
    pub disciplinary_action_id: String,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub created_at: Option<Instant>,
    pub school_id: SchoolId,
    pub incident_id: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Sanction {
    pub id: String,
    pub student_id: StudentId,
    pub disciplinary_action_id: String,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub created_at: Option<Instant>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Applied {
    pub id: String,
    pub student_id: StudentId,
    pub disciplinary_action_id: String,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub updated_at: Instant,
    pub school_id: SchoolId,
    pub incident_id: String,
    pub assigned_by_staff_id: ActorId,
    pub status: ActionStatus,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SetStatus {
    pub student_disciplinary_action_id: String,
    pub status: ActionStatus,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Resolve {
    pub incident_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolution_notes: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Decisions {
    pub incident_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolution_notes: Option<String>,
    pub involved_students: Vec<Participant>,
    #[serde(default)]
    pub sanctions: Vec<Sanction>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Outcomes {
    pub incident: Incident,
    pub involvements: Vec<Involvement>,
    pub sanctions: Vec<Applied>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Proposal {
    pub workflow: String,
    pub target_id: String,
    pub title: String,
    #[serde(deserialize_with = "Option::deserialize")]
    pub description: Option<String>,
    pub kind: Category,
    pub student_ids: Vec<StudentId>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Edit {
    pub request_id: String,
    pub expected_version: u32,
    pub proposal: Proposal,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Follow {
    pub request_id: String,
    pub incident_id: String,
    pub text: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Takeover {
    pub request_id: String,
    pub incident_id: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub school_id: SchoolId,
    pub workflow: String,
    pub target_id: String,
    pub version: u32,
    pub locked: bool,
    pub payload: Payload,
    pub history: Vec<Event>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    #[serde(serialize_with = "crate::serialize_instant")]
    pub at: Instant,
    pub subject_id: SubjectId,
    pub action: String,
    pub payload: Payload,
}

#[derive(Default, Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Payload {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<Box<Snapshot>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proposal: Option<Proposal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outcomes_need_review: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub previous: Option<Option<Decision>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decision: Option<Decision>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(untagged)]
pub enum Decision {
    Incident(Box<Incident>),
    Action(Box<Applied>),
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Snapshot {
    #[serde(flatten)]
    pub incident: Incident,
    pub participants: Vec<Involvement>,
    pub actions: Vec<Applied>,
}

pub fn required(s: &str) -> Result<String> {
    let s = s.trim();
    if s.is_empty() {
        return Err(Error::Invalid("Empty incident field"));
    }
    Ok(s.into())
}
pub fn note(s: Option<String>) -> Result<Option<String>> {
    s.map(|v| required(&v)).transpose()
}
impl Record {
    pub fn create(self, p: &Profile, now: Instant) -> Result<Incident> {
        if p.school_id != self.school_id {
            return Err(Error::Forbidden);
        }
        Ok(Incident {
            id: required(&self.id)?,
            school_id: self.school_id,
            reporter_id: p.actor_id.clone(),
            title: required(&self.title)?,
            description: required(&self.description)?,
            kind: self.kind,
            date: self.date,
            class_group_id: self.class_group_id,
            lesson_session_id: self.lesson_session_id,
            status: "open".into(),
            resolved_by_staff_id: None,
            resolution_notes: None,
            resolved_at: None,
            created_at: self.created_at.unwrap_or(now),
            updated_at: self.updated_at.unwrap_or(now),
        })
    }
}
impl Incident {
    pub fn revise(&mut self, input: Update, now: Instant) -> Result<()> {
        if let Some(title) = input.title {
            self.title = required(&title)?
        }
        if let Some(text) = input.description {
            self.description = required(&text)?
        }
        if let Some(lesson) = input.lesson_session_id {
            self.lesson_session_id = lesson
        }
        self.kind = input.kind.unwrap_or(self.kind);
        self.date = input.date.unwrap_or(self.date);
        self.updated_at = now;
        Ok(())
    }
    pub fn open(&self) -> Result<()> {
        match self.status.as_str() {
            "open" => Ok(()),
            "resolved" => Err(Error::Conflict(
                "INCIDENT_ALREADY_RESOLVED",
                format!("Incident {} is already resolved", self.id),
            )),
            _ => Err(Error::Conflict(
                "INCIDENT_NOT_OPEN",
                format!("Incident {} is not open", self.id),
            )),
        }
    }
    pub fn resolve(&mut self, notes: Option<String>, actor: &Profile, now: Instant) -> Result<()> {
        self.open()?;
        self.resolution_notes = Some(note(notes)?.unwrap_or_else(|| "Resolved".into()));
        self.resolved_at = Some(now);
        self.resolved_by_staff_id = Some(actor.actor_id.clone());
        self.updated_at = now;
        self.status = "resolved".into();
        Ok(())
    }
}
impl Configure {
    pub fn configure(self, school_id: SchoolId, now: Instant) -> Result<DisciplinaryAction> {
        if self.severity.is_some_and(|v| v <= 0. || !v.is_finite())
            || self.default_duration_days == Some(0)
        {
            return Err(Error::Invalid("Severity and duration must be positive"));
        }
        Ok(DisciplinaryAction {
            id: required(&self.id)?,
            school_id,
            name: required(&self.name)?,
            short_name: academic::short_name(&self.name, self.short_name.as_deref())?,
            kind: self.kind,
            severity: self.severity,
            default_duration_days: self.default_duration_days,
            description: note(self.description)?,
            created_at: self.created_at.unwrap_or(now),
        })
    }
}
impl Decisions {
    pub fn validate(&self) -> Result<()> {
        if self.involved_students.is_empty() {
            return Err(Error::Invalid("Student required"));
        }
        let mut students = std::collections::HashSet::new();
        for link in &self.involved_students {
            if !students.insert(&link.student_id) {
                return Err(Error::Conflict(
                    "DUPLICATE_STUDENT_IN_RESOLVE",
                    format!(
                        "Student {} appears more than once in involvedStudents",
                        link.student_id
                    ),
                ));
            }
        }
        for sanction in &self.sanctions {
            if !students.contains(&sanction.student_id) {
                return Err(Error::Conflict(
                    "SANCTION_STUDENT_NOT_INVOLVED",
                    format!(
                        "Student {} must be listed in involvedStudents before applying a sanction",
                        sanction.student_id
                    ),
                ));
            }
        }
        Ok(())
    }
}
impl Applied {
    pub fn transition(&mut self, status: ActionStatus, now: Instant) -> Result<()> {
        if self.status != ActionStatus::Active && self.status != status {
            return Err(Error::Conflict(
                "DISCIPLINARY_ACTION_STATUS_FINAL",
                format!("Disciplinary action {} status is final", self.id),
            ));
        }
        self.status = status;
        self.updated_at = now;
        Ok(())
    }
}
impl Proposal {
    pub fn clean(&mut self) -> Result<()> {
        self.target_id = required(&self.target_id)?;
        self.title = required(&self.title)?;
        if let Some(s) = &mut self.description {
            *s = s.trim().into()
        }
        if self.workflow != "discipline"
            || self.title.encode_utf16().count() > 500
            || self
                .description
                .as_ref()
                .is_some_and(|s| s.encode_utf16().count() > 20000)
            || self.student_ids.len() > 500
        {
            return Err(Error::Invalid("Invalid incident proposal"));
        }
        Ok(())
    }
}
impl State {
    pub fn initial(row: &Incident) -> Self {
        Self {
            school_id: row.school_id.clone(),
            workflow: "discipline".into(),
            target_id: row.id.clone(),
            version: 0,
            locked: false,
            payload: Payload::default(),
            history: vec![],
        }
    }
    pub fn append(
        &mut self,
        actor: &Profile,
        action: &str,
        payload: Payload,
        now: Instant,
    ) -> Result<()> {
        if action != "follow_up" {
            self.version = self.version.checked_add(1).ok_or(Error::Storage)?;
            if action == "staff_decision" {
                self.payload.outcomes_need_review = Some(false)
            } else {
                self.payload = payload.clone()
            }
            self.locked |= matches!(action, "taken_over" | "staff_decision");
        }
        self.history.push(Event {
            at: now,
            subject_id: actor.subject_id.clone(),
            action: action.into(),
            payload,
        });
        Ok(())
    }
}
impl Snapshot {
    pub fn official(&self) -> Proposal {
        let row = &self.incident;
        let mut student_ids = self
            .participants
            .iter()
            .map(|r| r.student_id.clone())
            .collect::<Vec<_>>();
        student_ids.sort_by(|a, b| a.as_str().cmp(b.as_str()));
        Proposal {
            workflow: "discipline".into(),
            target_id: row.id.clone(),
            title: row.title.clone(),
            description: Some(row.description.clone()),
            kind: row.kind,
            student_ids,
        }
    }
    pub fn has_outcomes(&self) -> bool {
        self.incident.status != "open" || !self.actions.is_empty()
    }
}
