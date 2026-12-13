use super::*;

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
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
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
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
    pub revision: u32,
    pub policy: SchoolPolicy,
    pub onboarding_completed: bool,
    pub onboarding_step: u32,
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

pub(super) fn bounded(text: &str, max: usize) -> bool {
    (1..=max).contains(&text.trim().encode_utf16().count())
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
