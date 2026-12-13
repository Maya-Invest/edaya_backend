use super::*;
use crate::domain::{
    notifications::delivery,
    school_life::{attendance, incidents},
};
use chrono::{Datelike, TimeZone};
use chrono_tz::Tz;
use wording::CATALOG;
type Events = BTreeMap<String, Channels>;
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Locale {
    Fr,
    En,
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Method {
    Sms,
    Whatsapp,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Switches {
    pub enable_email: bool,
    pub enable_push: bool,
    pub enable_sms: bool,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub school_id: SchoolId,
    pub default_locale: Locale,
    pub invitation_sms_enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phone_policy: Option<PhonePolicy>,
    pub account_invitation: BTreeMap<String, String>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub updated_at: Instant,
    #[serde(flatten)]
    pub switches: BTreeMap<String, Switches>,
}
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Channels {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub push: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phone: Option<bool>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Methods {
    pub allowed: Vec<Method>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub default: Option<Method>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PhonePolicy {
    pub business: Methods,
    pub invitation: Methods,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Configure {
    pub school_id: SchoolId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_locale: Option<Locale>,
    #[serde(default)]
    pub events: Events,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phone_policy: Option<PhonePolicy>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub invitation_sms_enabled: Option<bool>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub expected_updated_at: Option<Instant>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreviewInput {
    pub event: String,
    pub channel: String,
    pub locale: Locale,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Content {
    pub title: String,
    pub text: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub event: String,
    pub channel: String,
    pub locale: Locale,
    pub available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<Content>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct DeliveryMethods {
    #[serde(skip)]
    pub email: bool,
    pub business: Vec<Method>,
    pub invitation: Vec<Method>,
}
impl DeliveryMethods {
    pub fn business_policy(&self, settings: &Settings) -> Methods {
        let mut policy = settings
            .phone_policy
            .as_ref()
            .map(|p| p.business.clone())
            .unwrap_or(Methods {
                allowed: vec![Method::Sms],
                default: Some(Method::Sms),
            });
        policy.allowed.retain(|m| self.business.contains(m));
        policy
    }
    pub fn invitations(&self, settings: &Settings) -> Vec<Method> {
        let policy = settings.phone_policy.as_ref().map(|p| &p.invitation);
        let mut methods: Vec<_> = self
            .invitation
            .iter()
            .copied()
            .filter(|m| {
                policy.map_or(settings.invitation_sms_enabled && *m == Method::Sms, |p| {
                    p.allowed.contains(m)
                })
            })
            .collect();
        methods.sort_by_key(|m| Some(*m) != policy.and_then(|p| p.default));
        methods.dedup();
        methods
    }
}
impl Settings {
    pub fn defaults(school: &School) -> Self {
        Self {
            school_id: school.id.clone(),
            default_locale: Locale::Fr,
            invitation_sms_enabled: false,
            phone_policy: None,
            account_invitation: BTreeMap::new(),
            created_at: school.created_at,
            updated_at: school.created_at,
            switches: CATALOG
                .iter()
                .map(|v| {
                    (
                        v.field.into(),
                        Switches {
                            enable_email: true,
                            enable_push: true,
                            enable_sms: false,
                        },
                    )
                })
                .collect(),
        }
    }
    pub fn update(
        mut self,
        q: Configure,
        at: Instant,
        available: &DeliveryMethods,
    ) -> Result<Self> {
        if self.school_id != q.school_id {
            return Err(Error::Forbidden);
        }
        if q.expected_updated_at
            .is_some_and(|t| t.timestamp_millis() != self.updated_at.timestamp_millis())
        {
            return Err(conflict(
                "NOTIFICATION_TEMPLATE_DOCUMENT_CONFLICT",
                "Notification settings were updated by another change",
            ));
        }
        if let Some(policy) = q.phone_policy {
            for (p, old, fallback, enabled) in [
                (
                    &policy.business,
                    self.phone_policy.as_ref().map(|v| &v.business),
                    true,
                    &available.business,
                ),
                (
                    &policy.invitation,
                    self.phone_policy.as_ref().map(|v| &v.invitation),
                    self.invitation_sms_enabled,
                    &available.invitation,
                ),
            ] {
                if p.allowed.len() > 2
                    || p.allowed.len() == 2 && p.allowed[0] == p.allowed[1]
                    || p.default.is_some_and(|d| !p.allowed.contains(&d))
                {
                    return Err(Error::Invalid("Invalid phone policy"));
                }
                if p.allowed.iter().any(|m| {
                    !enabled.contains(m)
                        && !old.map_or(fallback && *m == Method::Sms, |o| o.allowed.contains(m))
                }) {
                    return Err(conflict(
                        "method_unavailable",
                        "Delivery method unavailable for this purpose",
                    ));
                }
            }
            self.phone_policy = Some(policy)
        }
        if let Some(v) = q.invitation_sms_enabled {
            self.invitation_sms_enabled = v
        }
        if let Some(v) = q.default_locale {
            self.default_locale = v
        }
        for (k, changes) in q.events {
            let entry = CATALOG
                .iter()
                .find(|e| k == e.key)
                .ok_or(Error::Invalid("Unknown event"))?;
            let v = self.switches.get_mut(entry.field).ok_or(Error::Storage)?;
            if let Some(x) = changes.email {
                v.enable_email = x
            }
            if let Some(x) = changes.phone {
                v.enable_sms = x
            }
            if let Some(x) = changes.push {
                v.enable_push = x
            }
        }
        self.updated_at = at;
        Ok(self)
    }
}

mod preview;
mod rendering;

pub use rendering::{render_inbox, snapshot};
