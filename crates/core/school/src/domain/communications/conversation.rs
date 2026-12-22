use crate::domain::*;
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Destination {
    School,
    Teacher,
}
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum State {
    AwaitingSchool,
    AwaitingGuardian,
    Resolved,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Thread {
    pub id: String,
    pub school_id: SchoolId,
    pub guardian_id: ActorId,
    pub destination: Destination,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub teacher_id: Option<ActorId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub student_id: Option<StudentId>,
    pub assignment_ids: Vec<String>,
    pub subject: String,
    pub school_name: String,
    pub guardian_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub teacher_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub student_name: Option<String>,
    pub status: State,
    pub version: u32,
    pub last_sequence: u32,
    pub last_message: String,
    #[serde(serialize_with = "serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "serialize_instant")]
    pub updated_at: Instant,
    #[serde(serialize_with = "serialize_instant")]
    pub awaiting_since: Instant,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    pub id: String,
    pub school_id: SchoolId,
    pub conversation_id: String,
    pub sequence: u32,
    pub author_kind: Kind,
    pub author_id: ActorId,
    pub author_subject_id: SubjectId,
    pub author_name: String,
    pub body: String,
    #[serde(serialize_with = "serialize_instant")]
    pub created_at: Instant,
}
impl Thread {
    pub fn expect_version(&self, version: u32) -> Result<()> {
        if version != self.version {
            return Err(Error::Conflict(
                "CONVERSATION_CHANGED",
                "New activity is available. Review it before sending again.".into(),
            ));
        }
        Ok(())
    }
    pub fn resolve(&mut self, now: Instant) {
        self.status = State::Resolved;
        self.version += 1;
        self.updated_at = now;
    }
    pub fn append(
        &mut self,
        id: String,
        p: &Profile,
        name: String,
        body: &str,
        now: Instant,
    ) -> Note {
        let status = if p.kind == Kind::Guardian {
            State::AwaitingSchool
        } else {
            State::AwaitingGuardian
        };
        if self.status != status {
            self.awaiting_since = now
        }
        self.status = status;
        self.version += 1;
        self.last_sequence += 1;
        self.last_message =
            String::from_utf16_lossy(&body.encode_utf16().take(160).collect::<Vec<_>>());
        self.updated_at = now;
        Note {
            id,
            school_id: self.school_id.clone(),
            conversation_id: self.id.clone(),
            sequence: self.last_sequence,
            author_kind: p.kind,
            author_id: p.actor_id.clone(),
            author_subject_id: p.subject_id.clone(),
            author_name: name,
            body: body.into(),
            created_at: now,
        }
    }
    pub fn check_read(&self, through: u32) -> Result<()> {
        if through > self.last_sequence {
            return Err(Error::Conflict(
                "CONVERSATION_READ_INVALID",
                "Cannot mark unseen future messages read".into(),
            ));
        }
        Ok(())
    }
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Start {
    pub destination: Destination,
    pub teacher_id: Option<ActorId>,
    pub student_id: Option<StudentId>,
    pub subject: String,
    pub body: String,
    pub request_id: String,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeacherStart {
    pub student_id: StudentId,
    pub class_group_id: ClassId,
    pub guardian_id: ActorId,
    pub subject: String,
    pub body: String,
    pub request_id: String,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub request_id: String,
    pub conversation_id: String,
    pub expected_version: u32,
}
#[derive(Serialize, Deserialize)]
pub struct Reply {
    #[serde(flatten)]
    pub change: Change,
    pub body: String,
}
#[derive(Serialize, Deserialize)]
pub enum Command {
    Start(Start),
    Teacher(TeacherStart),
    Reply(Reply),
    Resolve(Change),
}
fn clean(value: &mut String, size: usize) -> Result<()> {
    *value = value.trim().into();
    if value.is_empty() || value.encode_utf16().count() > size {
        return Err(Error::Invalid("Invalid conversation field"));
    }
    Ok(())
}
impl Command {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Start(_) => "startConversation",
            Self::Teacher(_) => "startTeacherConversation",
            Self::Reply(_) => "replyConversation",
            Self::Resolve(_) => "resolveConversation",
        }
    }
    pub fn request(&self) -> &str {
        match self {
            Self::Start(v) => &v.request_id,
            Self::Teacher(v) => &v.request_id,
            Self::Reply(v) => &v.change.request_id,
            Self::Resolve(v) => &v.request_id,
        }
    }
    pub fn validate(&mut self) -> Result<()> {
        match self {
            Self::Start(q) => {
                if (q.destination == Destination::Teacher) != (q.teacher_id.is_some())
                    || q.teacher_id.is_some() && q.student_id.is_none()
                {
                    return Err(Error::Invalid("Invalid conversation destination"));
                }
                clean(&mut q.subject, 200)?;
                clean(&mut q.body, 10000)?;
                clean(&mut q.request_id, 200)
            }
            Self::Teacher(q) => {
                clean(&mut q.subject, 200)?;
                clean(&mut q.body, 10000)?;
                clean(&mut q.request_id, 200)
            }
            Self::Reply(Reply { body, change }) => {
                clean(body, 10000)?;
                change.validate()
            }
            Self::Resolve(q) => q.validate(),
        }
    }
}
impl Change {
    fn validate(&mut self) -> Result<()> {
        clean(&mut self.conversation_id, 200)?;
        if self.expected_version == 0 {
            return Err(Error::Invalid("Invalid conversation version"));
        }
        clean(&mut self.request_id, 200)
    }
}
#[derive(Deserialize, Serialize, Default, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Order {
    #[default]
    Latest,
    OldestAwaiting,
}
#[derive(Deserialize, Serialize, Default)]
#[serde(default)]
pub struct Query {
    pub search: Option<String>,
    pub destination: Option<Destination>,
    pub status: Option<State>,
    pub order: Order,
    pub offset: u32,
    pub limit: Option<u32>,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetailQuery {
    pub conversation_id: String,
    pub before_sequence: Option<u32>,
    pub limit: Option<u32>,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Read {
    pub conversation_id: String,
    pub through_sequence: u32,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecipientsQuery {
    pub student_id: Option<StudentId>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FamilyQuery {
    pub student_id: StudentId,
    pub class_group_id: ClassId,
}
#[derive(Serialize, Deserialize)]
pub struct Contact {
    pub id: ActorId,
    pub name: String,
}
#[derive(Serialize)]
pub struct TeacherContact {
    #[serde(flatten)]
    pub teacher: Contact,
    pub subjects: Vec<String>,
    #[serde(skip)]
    pub assignment_ids: Vec<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Recipients {
    pub school_name: String,
    pub school_available: bool,
    pub teachers: Vec<TeacherContact>,
}
#[derive(Serialize)]
pub struct Actions {
    pub reply: bool,
    pub resolve: bool,
    pub reason: Option<&'static str>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    #[serde(flatten)]
    pub thread: Thread,
    pub unread: bool,
    pub allowed_actions: Actions,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub items: Vec<Summary>,
    pub total: u64,
    pub unread_count: u64,
    pub offset: u32,
    pub limit: u32,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Detail {
    pub conversation: Summary,
    pub messages: Vec<Note>,
    pub has_more: bool,
}
pub struct Scope<'a> {
    pub profile: &'a Profile,
    pub now: Instant,
    pub school: bool,
    pub review: bool,
    pub reply: bool,
}
pub struct Live {
    pub thread: Thread,
    pub family: bool,
    pub teaching: bool,
    pub unread: bool,
}
#[derive(Deserialize)]
pub struct AssignmentContact {
    pub teacher: Contact,
    pub assignment: String,
    pub subject: Option<String>,
}
#[derive(Default, Deserialize)]
pub struct Totals {
    pub total: u64,
    pub unread: u64,
    pub unresolved: u64,
}
