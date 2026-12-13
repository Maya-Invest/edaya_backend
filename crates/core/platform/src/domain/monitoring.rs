use super::*;

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub coverage_start: Option<NaiveDate>,
    pub human_active7: u64,
    pub human_active30: u64,
    pub machine_requests30: u64,
    pub schools: u64,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Conversions {
    pub issued: u64,
    pub converted: u64,
    pub onboarding_completed: u64,
}

#[derive(Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryCount {
    pub total: u64,
    pub failed: u64,
    pub uncertain: u64,
    pub summary_only: u64,
}

#[derive(Default, Debug)]
pub enum OrganizationFilter {
    #[default]
    Any,
    Unassigned,
    Assigned(String),
}

#[derive(Debug)]
pub struct DirectoryQuery {
    pub limit: u32,
    pub offset: u32,
    pub search: Option<String>,
    pub organization: OrganizationFilter,
    pub active: Option<bool>,
    pub id: Option<SchoolId>,
}

#[derive(Debug)]
pub struct OrganizationQuery {
    pub limit: u32,
    pub offset: u32,
    pub search: Option<String>,
    pub ids: Option<Vec<String>>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Retry {
    pub request_id: String,
    pub school_id: SchoolId,
    pub id: String,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub updated_at: Instant,
    pub reason: String,
}

impl Retry {
    pub fn unavailable() -> Error {
        Error::Conflict(
            "OPERATION_RETRY_UNAVAILABLE",
            "Reload the operation; only eligible failed work can be retried".into(),
        )
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: String,
    pub school_id: Option<SchoolId>,
    pub kind: String,
    pub status: String,
    pub attempts: u32,
    pub failure_code: Option<String>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub updated_at: Instant,
    pub retryable: bool,
}

impl Job {
    pub fn check_retry(&self, cmd: &Retry) -> Result<()> {
        if self.retryable
            && self.id == cmd.id
            && self.school_id.as_ref() == Some(&cmd.school_id)
            && self.updated_at == cmd.updated_at
        {
            Ok(())
        } else {
            Err(Retry::unavailable())
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Activity {
    pub id: String,
    pub actor_id: SubjectId,
    pub school_id: Option<SchoolId>,
    pub action: String,
    pub resource_type: String,
    pub resource_id: String,
    pub reason: Option<String>,
    pub outcome: String,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AuditFilter {
    pub school_id: Option<SchoolId>,
    pub actor_id: Option<SubjectId>,
    pub action: Option<String>,
    pub outcome: Option<String>,
    pub from: Option<Instant>,
    pub to: Option<Instant>,
    #[serde(default)]
    pub offset: u32,
    pub limit: Option<u32>,
    pub search: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct JobsFilter {
    pub school_id: Option<SchoolId>,
    pub kind: Option<String>,
    pub status: Option<String>,
    pub failure_code: Option<String>,
    pub retryable: Option<bool>,
    pub from: Option<Instant>,
    pub to: Option<Instant>,
    #[serde(default)]
    pub offset: u32,
    pub limit: Option<u32>,
    pub search: Option<String>,
}

fn valid_filters(limit: Option<u32>, search: Option<&str>, fields: &[Option<&str>]) -> bool {
    limit.is_none_or(|l| (1..=100).contains(&l))
        && search.is_none_or(|s| s.encode_utf16().count() <= 200)
        && fields.iter().flatten().all(|v| bounded(v, 200))
}

impl AuditFilter {
    pub fn validate(&self) -> Result<()> {
        if !valid_filters(
            self.limit,
            self.search.as_deref(),
            &[
                self.school_id.as_ref().map(SchoolId::as_str),
                self.actor_id.as_ref().map(SubjectId::as_str),
                self.action.as_deref(),
            ],
        ) || self
            .outcome
            .as_deref()
            .is_some_and(|v| !matches!(v, "succeeded" | "denied" | "failed"))
        {
            return Err(Error::Invalid("Invalid activity filter"));
        }
        Ok(())
    }
}

impl JobsFilter {
    pub fn validate(&self) -> Result<()> {
        if !valid_filters(
            self.limit,
            self.search.as_deref(),
            &[
                self.school_id.as_ref().map(SchoolId::as_str),
                self.kind.as_deref(),
                self.status.as_deref(),
                self.failure_code.as_deref(),
            ],
        ) {
            return Err(Error::Invalid("Invalid operation filter"));
        }
        Ok(())
    }
}
