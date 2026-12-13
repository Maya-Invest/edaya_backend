use super::*;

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
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub date: Instant,
    pub kind: Category,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class_group_id: Option<ClassId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lesson_session_id: Option<LessonId>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub created_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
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
    #[serde(serialize_with = "crate::domain::serialize_instant")]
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
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub resolved_at: Option<Instant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolved_by_staff_id: Option<ActorId>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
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
        serialize_with = "crate::domain::people::optional_instant"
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
        serialize_with = "crate::domain::people::optional_instant"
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
        serialize_with = "crate::domain::people::optional_instant"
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
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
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
