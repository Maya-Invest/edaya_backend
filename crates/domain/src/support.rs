use super::*;
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Priority {
    Normal,
    High,
    Urgent,
}
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    Open,
    InProgress,
    WaitingForSchool,
    Resolved,
    Closed,
}
impl Status {
    pub fn done(self) -> bool {
        matches!(self, Self::Resolved | Self::Closed)
    }
}
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum GrantState {
    Requested,
    Approved,
    Revoked,
}
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Decision {
    Approve,
    Revoke,
}
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq)]
pub enum Action {
    #[serde(rename = "school.summary")]
    Summary,
    #[serde(rename = "school.structure")]
    Structure,
    #[serde(rename = "school.onboarding")]
    Onboarding,
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    pub id: String,
    pub author_id: SubjectId,
    pub text: String,
    pub internal: bool,
    #[serde(serialize_with = "serialize_instant")]
    pub created_at: Instant,
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Case {
    pub id: String,
    pub school_id: SchoolId,
    pub subject: String,
    pub description: String,
    pub assignee_id: Option<ActorId>,
    pub priority: Priority,
    pub status: Status,
    pub created_by: SubjectId,
    pub replies: Vec<Comment>,
    pub revision: u32,
    #[serde(serialize_with = "serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "serialize_instant")]
    pub updated_at: Instant,
}
impl Case {
    pub fn public(&mut self) {
        self.replies.retain(|v| !v.internal)
    }
    pub fn edit(&mut self, revision: u32, now: Instant) -> Result<()> {
        check_revision(self.revision, revision)?;
        self.revision += 1;
        self.updated_at = now;
        Ok(())
    }
}
pub fn check_revision(current: u32, expected: u32) -> Result<()> {
    if current != expected {
        return Err(Error::Conflict(
            "ADMIN_REVISION_CONFLICT",
            "This record changed. Reload before saving.".into(),
        ));
    }
    Ok(())
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AccessGrant {
    pub id: String,
    pub school_id: SchoolId,
    pub case_id: String,
    pub operator_id: ActorId,
    pub actions: Vec<Action>,
    pub status: GrantState,
    pub owner_subject_id: SubjectId,
    #[serde(serialize_with = "serialize_instant")]
    pub expires_at: Instant,
    #[serde(serialize_with = "people::optional_instant")]
    pub approved_at: Option<Instant>,
    pub revision: u32,
    #[serde(serialize_with = "serialize_instant")]
    pub created_at: Instant,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manager {
    pub subject: SubjectId,
    pub school_id: SchoolId,
    pub staff_id: ActorId,
    pub configure: bool,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Context {
    pub school_id: SchoolId,
    pub is_owner: bool,
    pub active: bool,
}
#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Filter {
    pub limit: Option<u32>,
    pub offset: u32,
    pub search: Option<String>,
    pub unresolved: Option<bool>,
}
impl Filter {
    pub fn validate(&mut self) -> Result<()> {
        if let Some(text) = &mut self.search {
            *text = text.trim().to_lowercase();
            if text.encode_utf16().count() > 200 {
                return Err(Error::Invalid("Invalid support search"));
            }
        }
        if !(1..=100).contains(&self.limit.unwrap_or(25)) {
            return Err(Error::Invalid("Invalid support limit"));
        }
        Ok(())
    }
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Create {
    pub request_id: String,
    pub school_id: SchoolId,
    pub subject: String,
    pub description: String,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Update {
    pub request_id: String,
    pub revision: u32,
    pub id: String,
    pub assignee_id: Option<ActorId>,
    pub status: Status,
    pub priority: Priority,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Reply {
    pub request_id: String,
    pub revision: u32,
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub internal: bool,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    pub request_id: String,
    pub case_id: String,
    pub actions: Vec<Action>,
    pub minutes: u32,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Decide {
    pub request_id: String,
    pub revision: u32,
    pub id: String,
    pub decision: Decision,
}
#[derive(Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Read {
    pub request_id: String,
    pub grant_id: String,
    pub action: Action,
}
#[derive(Serialize)]
pub enum Command {
    Create(Create),
    Update(Update),
    Reply(Reply),
    Request(Request),
    Decide(Decide),
    Read(Read),
}
fn clean(v: &mut String, min: usize, max: usize) -> Result<()> {
    *v = v.trim().into();
    if !(min..=max).contains(&v.encode_utf16().count()) {
        return Err(Error::Invalid("Invalid support field"));
    }
    Ok(())
}
impl Command {
    pub fn validate(&mut self) -> Result<()> {
        let key = match self {
            Self::Create(q) => {
                clean(&mut q.subject, 3, 200)?;
                clean(&mut q.description, 3, 5000)?;
                &mut q.request_id
            }
            Self::Update(q) => {
                clean(&mut q.id, 1, 200)?;
                &mut q.request_id
            }
            Self::Reply(q) => {
                clean(&mut q.id, 1, 200)?;
                clean(&mut q.text, 1, 5000)?;
                &mut q.request_id
            }
            Self::Request(q) => {
                if q.actions.is_empty() || !(1..=60).contains(&q.minutes) {
                    return Err(Error::Invalid("Invalid support access request"));
                }
                clean(&mut q.case_id, 1, 200)?;
                &mut q.request_id
            }
            Self::Decide(q) => {
                clean(&mut q.id, 1, 200)?;
                &mut q.request_id
            }
            Self::Read(q) => {
                clean(&mut q.grant_id, 1, 200)?;
                &mut q.request_id
            }
        };
        clean(key, 1, 200)
    }
    pub fn identity(&self) -> (&'static str, &str, &'static str) {
        match self {
            Self::Create(q) => ("support.case.create", &q.request_id, "support-case"),
            Self::Update(q) => ("support.case.update", &q.request_id, "support-case"),
            Self::Reply(q) => ("support.case.reply", &q.request_id, "support-case"),
            Self::Request(q) => ("support.access.request", &q.request_id, "support-grant"),
            Self::Decide(q) => ("support.access.decide", &q.request_id, "support-grant"),
            Self::Read(q) => ("support.access.read", &q.request_id, "support-grant"),
        }
    }
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Structure {
    pub academic_years: u64,
    pub grade_levels: u64,
    pub class_groups: u64,
}
#[derive(Serialize, Deserialize)]
pub struct Onboarding {
    pub completed: bool,
    pub step: u8,
}
#[derive(Serialize, Deserialize)]
pub struct Summary {
    pub name: String,
    pub country: Option<String>,
    pub city: Option<String>,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Projection {
    pub school_id: SchoolId,
    pub action: Action,
    pub summary: Option<Summary>,
    pub structure: Option<Structure>,
    pub onboarding: Option<Onboarding>,
}
#[derive(Serialize, Deserialize)]
pub enum View {
    Summary,
    Structure(Structure),
    Onboarding(Onboarding),
}
#[derive(Serialize, Deserialize)]
pub struct Permit {
    pub school: SchoolId,
    pub owner: SubjectId,
    pub action: Action,
}
#[derive(Serialize, Deserialize)]
pub enum Change {
    Case(Case),
    Grant(AccessGrant),
    Read(String, Projection),
}
impl Change {
    pub fn target(&self) -> (&str, &SchoolId) {
        match self {
            Self::Case(c) => (&c.id, &c.school_id),
            Self::Grant(g) => (&g.id, &g.school_id),
            Self::Read(id, p) => (id, &p.school_id),
        }
    }
}
