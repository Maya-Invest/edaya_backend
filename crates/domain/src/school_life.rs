use super::*;
use crate::assessments::required;
fn school() -> String {
    "school".into()
}
fn work() -> String {
    "work".into()
}
fn staff() -> String {
    "staff".into()
}
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CalendarEntry {
    pub id: String,
    pub school_id: SchoolId,
    pub academic_year_id: YearId,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub start_date: Instant,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub end_date: Instant,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_time: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_time: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    pub kind: String,
    #[serde(default)]
    pub is_non_school_day: bool,
    #[serde(default = "school")]
    pub scope_kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope_id: Option<String>,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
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
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "crate::serialize_instant")]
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
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub updated_at: Instant,
}

fn clean(value: &mut Option<String>) -> Result<()> {
    if let Some(v) = value {
        *v = required(v)?
    }
    Ok(())
}
impl CalendarEntry {
    pub fn validate(&mut self) -> Result<()> {
        self.id = required(&self.id)?;
        self.title = required(&self.title)?;
        for v in [
            &mut self.scope_id,
            &mut self.location,
            &mut self.description,
            &mut self.start_time,
            &mut self.end_time,
        ] {
            clean(v)?
        }
        if !matches!(self.kind.as_str(), "holiday" | "break" | "event" | "other")
            || !matches!(
                self.scope_kind.as_str(),
                "school" | "grade_level" | "class_group"
            )
            || (self.scope_kind == "school") != self.scope_id.is_none()
            || self
                .location
                .as_ref()
                .is_some_and(|s| s.encode_utf16().count() > 200)
        {
            return Err(Error::Invalid("Invalid calendar event"));
        }
        let valid = |v: &String| {
            v.len() == 5
                && v.as_bytes()[2] == b':'
                && chrono::NaiveTime::parse_from_str(v, "%H:%M").is_ok()
        };
        if self.start_date > self.end_date
            || !self.start_time.as_ref().is_none_or(valid)
            || !self.end_time.as_ref().is_none_or(valid)
            || self.end_time.is_some()
                && (self.start_time.is_none()
                    || self.start_date.date_naive() == self.end_date.date_naive()
                        && self.end_time <= self.start_time)
        {
            return Err(Error::Invalid("Invalid event time or date range"));
        }
        Ok(())
    }
    pub fn applies(&self, class: &Class) -> bool {
        self.school_id == class.school_id
            && self.academic_year_id == class.academic_year_id
            && match self.scope_kind.as_str() {
                "school" => true,
                "class_group" => self.scope_id.as_deref() == Some(class.id.as_str()),
                "grade_level" => self.scope_id.as_deref() == Some(class.grade_level_id.as_str()),
                _ => false,
            }
    }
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
        serialize_with = "crate::people::optional_instant"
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
