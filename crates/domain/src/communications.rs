use super::*;
use crate::{
    delivery::{Message, Status, Summary},
    intake::nullable,
};
use std::collections::BTreeMap;
mod settings;
mod wording;
pub use settings::*;
struct Entry {
    key: &'static str,
    field: &'static str,
    text: [[&'static str; 4]; 2],
}
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Audience {
    School,
    AllStaff,
    AllGuardians,
    AllStudents,
    ClassGroup,
    GradeLevel,
    StaffMember,
    Guardian,
    Student,
}
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Priority {
    #[default]
    Normal,
    Important,
    Urgent,
}
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    #[default]
    Draft,
    Published,
    Archived,
}
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Announcement {
    pub id: String,
    pub school_id: SchoolId,
    pub title: String,
    pub content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_by: Option<String>,
    pub status: Stage,
    pub priority: Priority,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub published_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub expires_at: Option<Instant>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Create {
    pub id: String,
    pub school_id: SchoolId,
    pub title: String,
    pub content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_by: Option<String>,
    #[serde(default)]
    pub priority: Priority,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub created_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub expires_at: Option<Instant>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Amend {
    pub announcement_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority: Option<Priority>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub expires_at: Option<Option<Instant>>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TargetInput {
    pub id: String,
    pub announcement_id: String,
    pub target_kind: Audience,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_id: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub created_at: Option<Instant>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    pub id: String,
    pub announcement_id: String,
    pub target_kind: Audience,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_id: Option<String>,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Publish {
    pub announcement_id: String,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub published_at: Option<Instant>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Contact {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notification_email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notification_phone: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Recipient {
    pub kind: Kind,
    pub id: ActorId,
    pub subject_id: SubjectId,
}

fn text(v: String) -> Result<String> {
    if v.trim().is_empty() {
        Err(Error::Invalid("A value is required"))
    } else {
        Ok(v.trim().into())
    }
}
fn conflict(code: &'static str, detail: &str) -> Error {
    Error::Conflict(code, detail.into())
}
impl Create {
    pub fn draft(self, at: Instant) -> Result<Announcement> {
        Ok(Announcement {
            id: text(self.id)?,
            school_id: self.school_id,
            title: text(self.title)?,
            content: text(self.content)?,
            created_by: self.created_by.map(text).transpose()?,
            status: Stage::Draft,
            priority: self.priority,
            created_at: self.created_at.unwrap_or(at),
            published_at: None,
            expires_at: self.expires_at,
        })
    }
}
impl TargetInput {
    pub fn build(self, at: Instant) -> Result<Target> {
        let broadcast = matches!(
            self.target_kind,
            Audience::School | Audience::AllStaff | Audience::AllGuardians | Audience::AllStudents
        );
        if broadcast == self.target_id.is_some() {
            return Err(Error::Invalid("Invalid audience identifier"));
        }
        Ok(Target {
            id: text(self.id)?,
            announcement_id: text(self.announcement_id)?,
            target_kind: self.target_kind,
            target_id: self.target_id.map(text).transpose()?,
            created_at: self.created_at.unwrap_or(at),
        })
    }
}
impl Announcement {
    fn check(self) -> Result<Self> {
        if let (Some(exp), Some(start)) = (self.expires_at, self.published_at)
            && exp.date_naive() < start.date_naive()
        {
            return Err(Error::Invalid("Expiry cannot precede publication"));
        }
        Ok(self)
    }
    pub fn update(mut self, q: Amend) -> Result<Self> {
        if let Some(v) = q.title {
            self.title = text(v)?
        }
        if let Some(v) = q.content {
            self.content = text(v)?
        }
        if let Some(v) = q.priority {
            self.priority = v
        }
        if let Some(v) = q.expires_at {
            self.expires_at = v
        }
        self.check()
    }
    pub fn published(mut self, at: Instant) -> Result<Self> {
        self.status = Stage::Published;
        self.published_at = Some(at);
        self.check()
    }
    pub fn archive(mut self) -> Result<Self> {
        if self.status != Stage::Published {
            return Err(Error::Conflict(
                "ARCHIVE_REQUIRES_PUBLISHED_ANNOUNCEMENT",
                format!(
                    "Announcement {} must be published before archiving",
                    self.id
                ),
            ));
        }
        self.status = Stage::Archived;
        self.expires_at = None;
        Ok(self)
    }
    pub fn visible(&self, at: Instant) -> bool {
        self.status == Stage::Published && self.expires_at.is_none_or(|v| v > at)
    }
    pub fn message(&self, r: Recipient) -> Result<Message> {
        let at = self.published_at.ok_or(Error::Storage)?;
        let id = r.delivery_id(&self.school_id, &self.id);
        Ok(Message {
            summary: Summary {
                id,
                school_id: self.school_id.clone(),
                announcement_id: Some(self.id.clone()),
                event_key: None,
                source_key: Some(self.id.clone()),
                recipient_kind: Some(r.kind),
                recipient_id: Some(r.id),
                title: self.title.clone(),
                status: Status::Pending,
                provider_message_id: None,
                failure_reason: None,
                sent_at: None,
                read_at: None,
                created_at: at,
                updated_at: at,
            },
            subject_id: r.subject_id,
            body: self.content.clone(),
        })
    }
}
pub fn component(v: &str) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for b in v.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char)
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}
impl Recipient {
    pub fn delivery_id(&self, school: &SchoolId, key: &str) -> String {
        let kind = match self.kind {
            Kind::Staff => "staff",
            Kind::Teacher => "teacher",
            Kind::Guardian => "guardian",
            Kind::Student => "student",
        };
        format!(
            "delivery:v2:{}",
            [
                school.as_str(),
                key,
                self.subject_id.as_str(),
                kind,
                self.id.as_str()
            ]
            .map(component)
            .join(":")
        )
    }
}
impl Contact {
    pub fn apply(self, mut v: catalog::StaffMember) -> catalog::StaffMember {
        let trim = |s: Option<String>| s.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
        v.notification_phone = trim(self.notification_phone);
        v.notification_email = trim(self.notification_email);
        v
    }
}
impl Recipient {
    pub fn notice(
        &self,
        school: &SchoolId,
        event: &str,
        key: &str,
        copy: Content,
        at: Instant,
    ) -> Message {
        Message {
            summary: Summary {
                id: self.delivery_id(school, key),
                school_id: school.clone(),
                announcement_id: None,
                event_key: Some(event.into()),
                source_key: Some(key.into()),
                recipient_kind: Some(self.kind),
                recipient_id: Some(self.id.clone()),
                title: copy.title,
                status: Status::Pending,
                provider_message_id: None,
                failure_reason: None,
                sent_at: None,
                read_at: None,
                created_at: at,
                updated_at: at,
            },
            subject_id: self.subject_id.clone(),
            body: copy.text,
        }
    }
}
