//! Policy resolved by Platform and enforced by School.
use crate::SchoolId;
use serde::{Deserialize, Serialize};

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
