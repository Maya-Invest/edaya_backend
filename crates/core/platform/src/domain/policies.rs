use super::*;
pub use edaya_kernel::policy::{Channel, Effective, Notifications};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemSettings {
    pub revision: u32,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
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

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SettingsCommand {
    pub request_id: String,
    pub revision: u32,
    pub settings: Settings,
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
