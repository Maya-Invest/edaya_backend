use super::*;

fn work() -> String {
    "work".into()
}
fn staff() -> String {
    "staff".into()
}
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    pub id: String,
    pub school_id: SchoolId,
    pub student_id: StudentId,
    pub author_staff_id: ActorId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default = "work")]
    pub category: String,
    pub body: String,
    #[serde(default = "staff")]
    pub visibility: String,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub updated_at: Instant,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Health {
    pub id: String,
    pub school_id: SchoolId,
    pub student_id: StudentId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blood_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allergies: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub emergency_protocols: Option<String>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub updated_at: Instant,
}
impl Note {
    pub fn validate(&mut self) -> Result<()> {
        self.id = required(&self.id)?;
        self.body = required(&self.body)?;
        clean(&mut self.title)?;
        if self.created_at > self.updated_at
            || !matches!(
                self.visibility.as_str(),
                "staff" | "admin_only" | "guardian_visible"
            )
            || !matches!(
                self.category.as_str(),
                "behavior" | "work" | "progress" | "encouragement"
            )
        {
            return Err(Error::Invalid("Invalid note"));
        }
        Ok(())
    }
}
impl Health {
    pub fn validate(&mut self) -> Result<()> {
        self.id = required(&self.id)?;
        clean(&mut self.allergies)?;
        clean(&mut self.emergency_protocols)?;
        if self.created_at > self.updated_at
            || self.blood_type.as_deref().is_some_and(|v| {
                !matches!(v, "A+" | "A-" | "B+" | "B-" | "AB+" | "AB-" | "O+" | "O-")
            })
        {
            return Err(Error::Invalid("Invalid student health profile"));
        }
        Ok(())
    }
}
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WriteHealth {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub student_id: StudentId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blood_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allergies: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub emergency_protocols: Option<String>,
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
pub struct CreateNote {
    pub id: String,
    pub student_id: StudentId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    pub body: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visibility: Option<String>,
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
pub struct EditNote {
    pub note_id: String,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub title: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visibility: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub updated_at: Option<Instant>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NoteQuery {
    pub student_id: StudentId,
    pub include_authors: bool,
}

fn nullable<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Option<T>>, D::Error> {
    Option::deserialize(d).map(Some)
}
impl CreateNote {
    pub fn create(self, p: &Profile, now: Instant) -> Result<Note> {
        let mut row = Note {
            id: self.id,
            school_id: p.school_id.clone(),
            student_id: self.student_id,
            author_staff_id: p.actor_id.clone(),
            title: self.title,
            category: self.category.unwrap_or_else(work),
            body: self.body,
            visibility: self.visibility.unwrap_or_else(staff),
            created_at: self.created_at.unwrap_or(now),
            updated_at: self.updated_at.unwrap_or(now),
        };
        row.validate()?;
        Ok(row)
    }
}
impl Note {
    pub fn update(mut self, c: EditNote, now: Instant) -> Result<Self> {
        // The pinned command rebuilds the note without its category. The domain default applies.
        if c.category
            .as_deref()
            .is_some_and(|v| !matches!(v, "behavior" | "work" | "progress" | "encouragement"))
        {
            return Err(Error::Invalid("Invalid note category"));
        }
        self.title = c.title.unwrap_or(self.title);
        self.category = work();
        self.body = c.body.unwrap_or(self.body);
        self.visibility = c.visibility.unwrap_or(self.visibility);
        self.updated_at = now;
        self.validate()?;
        Ok(self)
    }
}

pub(super) fn clean(value: &mut Option<String>) -> Result<()> {
    if let Some(v) = value {
        *v = required(v)?
    }
    Ok(())
}
