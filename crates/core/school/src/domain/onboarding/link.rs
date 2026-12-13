use crate::domain::{
    academics::{catalog::StaffMember, teaching::Teacher},
    notifications::messaging::{Language, Medium},
    people::family::Guardian,
    *,
};
use edaya_kernel::contact::Identifier;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Pending,
    ReissueRequired,
    Accepted,
    Revoked,
    Expired,
}
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Delivery {
    Queued,
    Submitted,
    Failed,
    Uncertain,
    Skipped,
}
pub use crate::domain::communications::Method as PhoneMethod;
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Invite {
    pub id: String,
    pub school_id: SchoolId,
    pub kind: Kind,
    pub target_id: ActorId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phone_method: Option<PhoneMethod>,
    pub contact_channel: Medium,
    pub contact_value: String,
    pub delivery_status: Delivery,
    pub status: Status,
    #[serde(serialize_with = "serialize_instant")]
    pub expires_at: Instant,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "people::optional_instant"
    )]
    pub accepted_at: Option<Instant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accepted_subject_id: Option<SubjectId>,
    pub created_by_staff_id: ActorId,
    #[serde(serialize_with = "serialize_instant")]
    pub created_at: Instant,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "people::optional_instant"
    )]
    pub last_sent_at: Option<Instant>,
}
impl Invite {
    pub fn public(mut self) -> Self {
        self.contact_value = mask(&self.contact_value);
        self
    }
    pub fn usable(&self, now: Instant) -> Result<()> {
        match self.status {
            Status::Revoked | Status::ReissueRequired => Err(Error::Conflict(
                "INVITATION_REVOKED",
                "This invitation has been revoked".into(),
            )),
            Status::Expired => Err(expired()),
            Status::Pending if self.expires_at <= now => Err(expired()),
            _ => Ok(()),
        }
    }
    pub fn mark_revoked(&mut self) -> Result<()> {
        if self.status == Status::Accepted {
            return Err(Error::Conflict(
                "INVITATION_ALREADY_ACCEPTED",
                "Accepted invitations cannot be revoked".into(),
            ));
        }
        self.status = Status::Revoked;
        Ok(())
    }
    pub fn matches(&self, addresses: &[Identifier]) -> bool {
        addresses.iter().any(|a| {
            a.kind == self.contact_channel
                && normalize(a.kind, &a.value).as_deref() == Some(self.contact_value.as_str())
        })
    }
}
fn expired() -> Error {
    Error::Conflict("INVITATION_EXPIRED", "This invitation has expired".into())
}
pub fn mask(value: &str) -> String {
    if let Some((name, domain)) = value.rsplit_once('@') {
        format!("{}•••@{}", name.chars().next().unwrap_or('•'), domain)
    } else {
        format!(
            "•••{}",
            value
                .chars()
                .skip(value.chars().count().saturating_sub(4))
                .collect::<String>()
        )
    }
}
pub fn normalize(channel: Medium, value: &str) -> Option<String> {
    match channel {
        Medium::Email => {
            let v = value.trim().to_lowercase();
            let (local, domain) = v.split_once('@')?;
            let (first, tail) = domain.split_once('.')?;
            (!local.is_empty()
                && !domain.contains('@')
                && v.encode_utf16().count() <= 254
                && !first.is_empty()
                && !tail.is_empty()
                && !v.contains(char::is_whitespace))
            .then_some(v)
        }
        Medium::Phone => {
            let v = value.trim().replace([' ', '(', ')', '-', '.'], "");
            let n = v.strip_prefix('+')?;
            ((7..=15).contains(&n.len())
                && !n.starts_with('0')
                && n.bytes().all(|c| c.is_ascii_digit()))
            .then_some(v)
        }
    }
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Send {
    pub kind: Kind,
    pub target_id: ActorId,
    pub locale: Option<Language>,
    pub phone_method: Option<PhoneMethod>,
    pub contact_channel: Option<Medium>,
    pub contact_value: String,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Resend {
    pub invitation_id: String,
    pub locale: Option<Language>,
    pub phone_method: Option<PhoneMethod>,
    pub contact_channel: Option<Medium>,
    pub contact_value: Option<String>,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Revoke {
    pub invitation_id: String,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Route {
    pub id: String,
    pub school: SchoolId,
    pub digest: String,
    pub contact: String,
    pub revision: u32,
    pub kind: Kind,
    pub pending: bool,
    pub queued: bool,
    pub accepted: Option<SubjectId>,
    pub owner: bool,
    #[serde(serialize_with = "serialize_instant")]
    pub expires: Instant,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInvite {
    pub id: String,
    pub kind: Kind,
    pub status: Status,
    #[serde(serialize_with = "serialize_instant")]
    pub expires_at: Instant,
    pub school_name: String,
    pub invitee_name: String,
    pub contact_channel: Medium,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Mail {
    pub invitation_id: String,
    pub actor_kind: Kind,
    pub contact_channel: Medium,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phone_method: Option<PhoneMethod>,
    pub invitee_name: String,
    pub school_name: String,
    pub destination: String,
    pub token: String,
    pub locale: Language,
    #[serde(serialize_with = "serialize_instant")]
    pub expires_at: Instant,
}
#[derive(Serialize, Deserialize)]
pub struct Completion {
    pub id: String,
    pub result: Delivery,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LinkSubject {
    pub subject_id: SubjectId,
    pub staff_member_id: Option<ActorId>,
    pub teacher_id: Option<ActorId>,
    pub guardian_id: Option<ActorId>,
    pub student_id: Option<ActorId>,
}

#[derive(Serialize)]
#[serde(tag = "kind", content = "entity", rename_all = "lowercase")]
pub enum Person {
    Staff(StaffMember),
    Guardian(Guardian),
    Teacher(Teacher),
    Student(Student),
}
impl Person {
    pub fn name(&self) -> String {
        let (a, b) = match self {
            Self::Staff(s) => (&s.first_name, &s.last_name),
            Self::Guardian(s) => (&s.first_name, &s.last_name),
            Self::Teacher(s) => (&s.first_name, &s.last_name),
            Self::Student(s) => (&s.first_name, &s.last_name),
        };
        format!("{a} {b}").trim().to_owned()
    }
    pub fn subject(&self) -> Option<&SubjectId> {
        match self {
            Self::Staff(s) => s.subject_id.as_ref(),
            Self::Guardian(s) => s.subject_id.as_ref(),
            Self::Teacher(s) => s.subject_id.as_ref(),
            Self::Student(s) => s.subject_id.as_ref(),
        }
    }
    pub fn bind(&mut self, subject: SubjectId) {
        match self {
            Self::Staff(s) => s.subject_id = Some(subject),
            Self::Guardian(s) => s.subject_id = Some(subject),
            Self::Teacher(s) => s.subject_id = Some(subject),
            Self::Student(s) => s.subject_id = Some(subject),
        }
    }
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Inbox {
    pub id: Option<String>,
    pub addresses: Vec<Identifier>,
    pub kind: Option<Kind>,
    pub actor: Option<ActorId>,
    pub selected: Option<SchoolId>,
}
