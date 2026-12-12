use super::*;
use chrono::NaiveDate;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Operator {
    pub id: ActorId,
    pub subject_id: SubjectId,
    pub email: String,
    pub permissions: Vec<String>,
    pub is_active: bool,
    pub revision: u32,
    pub created_by_subject_id: SubjectId,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub updated_at: Instant,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Organization {
    pub id: String,
    pub name: String,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub address: Option<String>,
    pub archived: bool,
    pub revision: u32,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    Email,
    Sms,
    Whatsapp,
    Push,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Notifications {
    pub enabled: Vec<Channel>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub preferred: Option<Channel>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SchoolPolicy {
    pub automatic_invitations: Option<bool>,
    pub teacher_codes: Option<bool>,
    pub spark: Option<bool>,
    pub active: bool,
    pub reason: String,
    pub organization_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notifications: Option<Notifications>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tenant {
    pub id: SchoolId,
    pub name: String,
    pub short_name: String,
    pub city: Option<String>,
    pub country: Option<String>,
    pub owner_subject_id: Option<SubjectId>,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
    pub revision: u32,
    pub policy: SchoolPolicy,
    pub onboarding_completed: bool,
    pub onboarding_step: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemSettings {
    pub revision: u32,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub initialized_at: Instant,
    #[serde(flatten)]
    pub settings: Settings,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Settings {
    pub creation_invitations_enabled: bool,
    pub creation_invitation_ttl_days: u32,
    pub ownership_transfer_ttl_days: u32,
    pub notify_email: Option<bool>,
    pub notify_sms: Option<bool>,
    pub notify_whatsapp: Option<bool>,
    pub notify_push: Option<bool>,
    pub profile_photo_max_bytes: u32,
    pub account_invitations_enabled: bool,
    pub automatic_invitations_default: bool,
    pub teacher_codes_enabled: bool,
    pub teacher_codes_default: bool,
    pub account_invitation_ttl_days: u32,
    pub spark_enabled: bool,
    pub spark_default: bool,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Effective {
    pub school_id: SchoolId,
    pub revision: u32,
    pub system_revision: u32,
    pub allowed_channels: Vec<Channel>,
    pub notifications: Option<Notifications>,
    pub active: bool,
    pub profile_photo_max_bytes: u32,
    pub account_invitations_enabled: bool,
    pub automatic_invitations: bool,
    pub teacher_codes: bool,
    pub account_invitation_ttl_days: u32,
    pub spark: bool,
    pub spark_enforcement: String,
}
impl Tenant {
    pub fn effective(&self, s: &SystemSettings) -> Effective {
        self.policy.effective(self.id.clone(), self.revision, s)
    }
}
impl SchoolPolicy {
    pub fn effective(&self, school_id: SchoolId, revision: u32, s: &SystemSettings) -> Effective {
        let system_revision = s.revision;
        let s = &s.settings;
        let allowed_channels: Vec<Channel> = [
            (Channel::Email, s.notify_email),
            (Channel::Sms, s.notify_sms),
            (Channel::Whatsapp, s.notify_whatsapp),
            (Channel::Push, s.notify_push),
        ]
        .into_iter()
        .filter_map(|(c, v)| v.unwrap_or(true).then_some(c))
        .collect();
        let p = self;
        let notifications = p.notifications.clone().map(|mut n| {
            n.enabled.retain(|c| allowed_channels.contains(c));
            n.preferred = n.preferred.filter(|c| allowed_channels.contains(c));
            n
        });
        Effective {
            school_id,
            revision,
            system_revision,
            allowed_channels,
            notifications,
            active: p.active,
            profile_photo_max_bytes: s.profile_photo_max_bytes,
            account_invitations_enabled: s.account_invitations_enabled,
            automatic_invitations: s.account_invitations_enabled
                && p.automatic_invitations
                    .unwrap_or(s.automatic_invitations_default),
            teacher_codes: s.teacher_codes_enabled
                && p.teacher_codes.unwrap_or(s.teacher_codes_default),
            account_invitation_ttl_days: s.account_invitation_ttl_days,
            spark: s.spark_enabled && p.spark.unwrap_or(s.spark_default),
            spark_enforcement: "blocked".into(),
        }
    }
}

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
pub struct SettingsCommand {
    pub request_id: String,
    pub revision: u32,
    pub settings: Settings,
    pub reason: String,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OperatorCommand {
    pub request_id: String,
    pub revision: u32,
    pub id: ActorId,
    pub active: bool,
    pub permissions: Vec<String>,
    pub reason: String,
}
#[derive(Serialize)]
pub enum Change {
    Retry(Retry),
    Organization(OrganizationCommand),
    School(SchoolCommand),
    Settings(SettingsCommand),
    Operator(OperatorCommand),
}
impl Change {
    pub fn command(&self) -> &'static str {
        match self {
            Self::Retry(_) => "platform.operation.retry",
            Self::Organization(_) => "platform.organization.save",
            Self::School(_) => "platform.school.update",
            Self::Settings(_) => "platform.settings.update",
            Self::Operator(_) => "platform.operator.update",
        }
    }
    pub fn request_id(&self) -> &str {
        match self {
            Self::Retry(v) => &v.request_id,
            Self::Organization(v) => &v.request_id,
            Self::School(v) => &v.request_id,
            Self::Settings(v) => &v.request_id,
            Self::Operator(v) => &v.request_id,
        }
    }
    pub fn reason(&self) -> &str {
        match self {
            Self::Retry(v) => &v.reason,
            Self::Organization(_) => "",
            Self::School(v) => &v.reason,
            Self::Settings(v) => &v.reason,
            Self::Operator(v) => &v.reason,
        }
    }
    pub fn validate(&self) -> Result<()> {
        let request = self.request_id().trim().encode_utf16().count();
        let reason = self.reason().trim().encode_utf16().count();
        if !(1..=200).contains(&request)
            || (!matches!(self, Self::Organization(_)) && !(3..=1000).contains(&reason))
        {
            return Err(Error::Invalid("Invalid request identifier or reason"));
        }
        match self {
            Self::Organization(v) => {
                let org = &v.organization;
                if !bounded(&v.id, 200)
                    || !bounded(&org.name, 200)
                    || org.email.as_ref().is_some_and(|s| {
                        !bounded(s, 254)
                            || !s.split_once('@').is_some_and(|(local, domain)| {
                                !local.is_empty() && domain.contains('.') && !domain.contains('@')
                            })
                    })
                    || org
                        .phone
                        .as_ref()
                        .is_some_and(|s| s.encode_utf16().count() > 50)
                    || org
                        .address
                        .as_ref()
                        .is_some_and(|s| s.encode_utf16().count() > 1000)
                {
                    return Err(Error::Invalid("Invalid organization"));
                }
            }
            Self::Retry(v) if !bounded(&v.id, 200) || !bounded(v.school_id.as_str(), 200) => {
                return Err(Error::Invalid("Invalid operation identifier"));
            }
            Self::School(v)
                if !bounded(v.school_id.as_str(), 200)
                    || v.organization_id.as_ref().is_some_and(|s| !bounded(s, 200)) =>
            {
                return Err(Error::Invalid("Invalid school policy"));
            }
            Self::Settings(v) => {
                let s = &v.settings;
                if !(262144..=8388608).contains(&s.profile_photo_max_bytes)
                    || [
                        s.creation_invitation_ttl_days,
                        s.ownership_transfer_ttl_days,
                        s.account_invitation_ttl_days,
                    ]
                    .iter()
                    .any(|n| !(1..=30).contains(n))
                {
                    return Err(Error::Invalid("Invalid settings"));
                }
            }
            Self::Operator(v)
                if v.permissions.is_empty() || v.id.as_str().encode_utf16().count() > 200 =>
            {
                return Err(Error::Invalid("Invalid operator update"));
            }
            _ => {}
        }
        Ok(())
    }
}
#[derive(Serialize, Deserialize)]
pub enum Changed {
    Retried(String),
    Organization(Organization),
    School(Box<Tenant>, Effective),
    Settings(SystemSettings),
    Operator(Operator),
}

impl SystemSettings {
    /// Initial settings from the pinned legacyPlatformSettings policy.
    pub fn initial(now: Instant) -> Self {
        Self {
            revision: 1,
            initialized_at: now,
            settings: Settings {
                creation_invitations_enabled: true,
                creation_invitation_ttl_days: 7,
                ownership_transfer_ttl_days: 7,
                notify_email: Some(true),
                notify_sms: Some(true),
                notify_whatsapp: Some(true),
                notify_push: Some(true),
                profile_photo_max_bytes: 1048576,
                account_invitations_enabled: true,
                automatic_invitations_default: true,
                teacher_codes_enabled: true,
                teacher_codes_default: true,
                account_invitation_ttl_days: 7,
                spark_enabled: true,
                spark_default: true,
            },
        }
    }

    pub fn update(self, input: &SettingsCommand) -> Result<Self> {
        let old = self.settings;
        let mut next = input.settings.clone();
        if (next.spark_enabled, next.spark_default) != (old.spark_enabled, old.spark_default) {
            return Err(Error::Conflict("SPARK_ENFORCEMENT_BLOCKED","Spark policy changes require the missing Spark application enforcement and qualification".into()));
        }
        if input.revision != self.revision {
            return Err(Error::Conflict(
                "ADMIN_REVISION_CONFLICT",
                "This record changed. Reload before saving.".into(),
            ));
        }
        next.notify_email = next.notify_email.or(old.notify_email).or(Some(true));
        next.notify_sms = next.notify_sms.or(old.notify_sms).or(Some(true));
        next.notify_whatsapp = next.notify_whatsapp.or(old.notify_whatsapp).or(Some(true));
        next.notify_push = next.notify_push.or(old.notify_push).or(Some(true));
        Ok(Self {
            revision: self.revision.checked_add(1).ok_or(Error::Storage)?,
            initialized_at: self.initialized_at,
            settings: next,
        })
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FirstOperator {
    subject_id: SubjectId,
    email: String,
}
impl FirstOperator {
    pub fn activate(self, id: ActorId, now: Instant) -> Result<Operator> {
        let email = self.email.trim().to_lowercase();
        if !email
            .split_once('@')
            .is_some_and(|(a, b)| !a.is_empty() && !b.is_empty() && !b.contains('@'))
            || email.contains(char::is_whitespace)
            || email.len() > 254
        {
            return Err(Error::Storage);
        }
        let catalog: serde_json::Value =
            serde_json::from_str(include_str!("../../../compatibility/permissions.json"))
                .map_err(|_| Error::Storage)?;
        let permissions = catalog["items"]
            .as_array()
            .ok_or(Error::Storage)?
            .iter()
            .filter(|p| {
                p["scopePolicy"]["mode"] == "platform"
                    && p["permission"] != "PLATFORM_REGISTER_SCHOOL"
            })
            .map(|p| {
                p["permission"]
                    .as_str()
                    .map(str::to_owned)
                    .ok_or(Error::Storage)
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Operator {
            id,
            subject_id: self.subject_id,
            email,
            permissions,
            is_active: true,
            revision: 1,
            created_by_subject_id: SubjectId::new("bootstrap")?,
            created_at: now,
            updated_at: now,
        })
    }
}

impl Operator {
    pub fn update(&self, change: &OperatorCommand, now: Instant) -> Result<Self> {
        if self.revision != change.revision {
            return Err(Error::Conflict(
                "ADMIN_REVISION_CONFLICT",
                "Operator changed. Reload before saving.".into(),
            ));
        }
        let mut permissions = vec![];
        for action in &change.permissions {
            if !permissions.contains(action) {
                permissions.push(action.clone())
            }
        }
        Ok(Self {
            permissions,
            is_active: change.active,
            revision: self.revision.checked_add(1).ok_or(Error::Storage)?,
            updated_at: now,
            ..self.clone()
        })
    }
}
fn bounded(text: &str, max: usize) -> bool {
    (1..=max).contains(&text.trim().encode_utf16().count())
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OrganizationCommand {
    pub id: String,
    pub request_id: String,
    pub revision: u32,
    pub organization: OrganizationInfo,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OrganizationInfo {
    pub name: String,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub address: Option<String>,
    pub archived: bool,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SchoolCommand {
    pub school_id: SchoolId,
    pub request_id: String,
    pub revision: u32,
    pub active: bool,
    pub reason: String,
    pub organization_id: Option<String>,
}
fn next_revision(previous: u32, given: u32) -> Result<u32> {
    if previous != given {
        return Err(Error::Conflict(
            "ADMIN_REVISION_CONFLICT",
            "This record changed. Reload before saving.".into(),
        ));
    }
    previous.checked_add(1).ok_or(Error::Storage)
}
impl OrganizationCommand {
    pub fn save(
        &self,
        existing: Option<&Organization>,
        has_schools: bool,
        now: Instant,
    ) -> Result<Organization> {
        if self.organization.archived && has_schools {
            return Err(Error::Conflict(
                "ORGANIZATION_NOT_EMPTY",
                "Remove all schools before archiving an organization".into(),
            ));
        }
        let info = &self.organization;
        Ok(Organization {
            id: self.id.clone(),
            name: info.name.trim().into(),
            email: info.email.clone(),
            phone: info.phone.clone(),
            address: info.address.clone(),
            archived: info.archived,
            revision: next_revision(existing.map_or(0, |o| o.revision), self.revision)?,
            created_at: existing.map_or(now, |o| o.created_at),
        })
    }
}
impl Tenant {
    pub fn revise(mut self, change: &SchoolCommand, group: Option<&Organization>) -> Result<Self> {
        if change.school_id != self.id {
            return Err(Error::Forbidden);
        }
        if let Some(id) = &change.organization_id
            && group.is_none_or(|org| org.id != *id || org.archived)
        {
            return Err(Error::Conflict(
                "ORGANIZATION_UNAVAILABLE",
                "Choose an active organization".into(),
            ));
        }
        self.revision = next_revision(self.revision, change.revision)?;
        self.policy.organization_id = change.organization_id.clone();
        self.policy.active = change.active;
        self.policy.reason = change.reason.trim().into();
        Ok(self)
    }
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Retry {
    pub request_id: String,
    pub school_id: SchoolId,
    pub id: String,
    #[serde(serialize_with = "crate::serialize_instant")]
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
    #[serde(serialize_with = "crate::serialize_instant")]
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
    #[serde(serialize_with = "crate::serialize_instant")]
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
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Preferences {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notifications: Option<Notifications>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub automatic_invitations: Option<bool>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub teacher_codes: Option<bool>,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreferenceChange {
    pub request_id: String,
    pub revision: u32,
    pub preferences: Preferences,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct PreferenceView {
    pub revision: u32,
    pub preferences: Preferences,
    pub effective: Effective,
}
impl Tenant {
    pub fn preferences(&self, settings: &SystemSettings) -> PreferenceView {
        PreferenceView {
            revision: self.revision,
            preferences: Preferences {
                notifications: self.policy.notifications.clone(),
                automatic_invitations: self.policy.automatic_invitations,
                teacher_codes: self.policy.teacher_codes,
            },
            effective: self.effective(settings),
        }
    }
    pub fn change_preferences(
        &mut self,
        cmd: &PreferenceChange,
        settings: &SystemSettings,
    ) -> Result<()> {
        if let Some(choice) = &cmd.preferences.notifications {
            let allowed = self.effective(settings).allowed_channels;
            let previous = self.policy.notifications.as_ref();
            let locked_changed = [
                Channel::Email,
                Channel::Sms,
                Channel::Whatsapp,
                Channel::Push,
            ]
            .iter()
            .any(|c| {
                !allowed.contains(c)
                    && choice.enabled.contains(c) != previous.is_none_or(|p| p.enabled.contains(c))
            });
            let invalid_default = match choice.preferred {
                Some(c) => {
                    !choice.enabled.contains(&c)
                        || !allowed.contains(&c) && previous.and_then(|p| p.preferred) != Some(c)
                }
                None => choice.enabled.iter().any(|c| allowed.contains(c)),
            };
            if invalid_default
                || locked_changed
                || choice
                    .enabled
                    .iter()
                    .enumerate()
                    .any(|(i, c)| choice.enabled[..i].contains(c))
            {
                return Err(Error::Conflict(
                    "INVALID_NOTIFICATION_CHANNELS",
                    "Choose an enabled default and preserve locked channels".into(),
                ));
            }
            self.policy.notifications = Some(choice.clone());
        }
        self.revision = next_revision(self.revision, cmd.revision)?;
        self.policy.teacher_codes = cmd.preferences.teacher_codes;
        self.policy.automatic_invitations = cmd.preferences.automatic_invitations;
        Ok(())
    }
}
