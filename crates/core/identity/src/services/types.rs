use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub struct Config {
    pub crypto: &'static dyn crate::ports::Crypto,
    pub origin: String,
    pub secret: String,
    pub keys: BTreeMap<String, String>,
    pub version: String,
    pub registration: bool,
    #[cfg(feature = "local-fixtures")]
    pub fixture_mfa_subjects: Option<Vec<String>>,
    pub whatsapp: bool,
    pub privileged_totp: bool,
    pub admin_emails: Vec<String>,
}
#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Call {
    pub action: String,
    pub body: Value,
    #[serde(default)]
    pub credential: String,
    #[serde(default)]
    pub ip: String,
    #[serde(default)]
    pub terms: Value,
    #[serde(default)]
    pub requires_totp: bool,
    #[serde(default)]
    pub teacher_eligible: bool,
    /// The partitioned host issues the code only after the commit is acknowledged.
    #[serde(skip)]
    pub defer_otp: bool,
}
#[derive(Serialize, Deserialize, Default)]
pub struct Output {
    pub body: Value,
    pub credential: Option<String>,
    pub delivery: Option<Value>,
    pub projection: Option<Value>,
}
impl Output {
    pub(super) fn body(body: Value) -> Self {
        Self {
            body,
            ..Default::default()
        }
    }
    pub(super) fn success() -> Self {
        Self::body(json!({"success":true}))
    }
    pub(super) fn logout() -> Self {
        Self {
            credential: Some(String::new()),
            ..Self::success()
        }
    }
}
