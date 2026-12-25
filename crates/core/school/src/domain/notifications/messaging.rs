use crate::domain::*;
#[derive(Serialize, Deserialize, Clone, Copy, Default)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    #[default]
    Fcm,
    Apns,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Installation {
    pub app_id: Kind,
    pub installation_id: String,
    #[serde(default)]
    pub provider: Provider,
}
#[derive(Deserialize)]
pub struct Register {
    #[serde(flatten)]
    pub device: Installation,
    pub token: String,
}
impl Installation {
    pub fn validate(&self) -> Result<()> {
        if self.installation_id.is_empty() || self.installation_id.encode_utf16().count() > 128 {
            return Err(Error::Invalid("Invalid installation identifier"));
        }
        Ok(())
    }
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub school_id: SchoolId,
    pub subject_id: SubjectId,
    pub kind: Kind,
    pub profile_id: ActorId,
}
#[derive(Serialize, Deserialize, Default)]
pub struct Primary {
    pub email: Option<String>,
    pub phone: Option<String>,
    #[serde(default)]
    pub methods: Vec<Method>,
    #[serde(default)]
    pub default_method: Option<Method>,
}
#[derive(Serialize, Deserialize, PartialEq, Clone, Copy, Default)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Custom,
    #[default]
    UseSignIn,
}
#[derive(Serialize, Deserialize, PartialEq, Clone, Copy, Default)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    Sms,
    Whatsapp,
    #[default]
    SchoolDefault,
}
pub use edaya_kernel::contact::{Language, Medium};
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locale: Option<Language>,
    pub email_source: Source,
    pub phone_source: Source,
    pub custom_email: Option<String>,
    pub custom_phone: Option<String>,
    pub email_enabled: bool,
    pub phone_enabled: bool,
    pub push_enabled: bool,
    pub phone_method: Method,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            locale: None,
            email_source: Source::UseSignIn,
            phone_source: Source::UseSignIn,
            custom_phone: None,
            custom_email: None,
            email_enabled: true,
            phone_enabled: false,
            push_enabled: false,
            phone_method: Method::SchoolDefault,
        }
    }
}
#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Patch {
    pub locale: Option<Language>,
    pub email_source: Option<Source>,
    pub phone_source: Option<Source>,
    pub email_enabled: Option<bool>,
    pub phone_enabled: Option<bool>,
    pub push_enabled: Option<bool>,
    pub phone_method: Option<Method>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Start {
    pub kind: Medium,
    pub value: String,
    #[serde(default)]
    pub locale: Language,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Confirm {
    pub challenge: String,
    pub code: String,
}
impl Confirm {
    pub fn validate(&self) -> Result<()> {
        if self.code.len() != 6
            || !self.code.bytes().all(|b| b.is_ascii_digit())
            || self.challenge.len() != 36
            || !self.challenge.bytes().enumerate().all(|(i, b)| {
                if matches!(i, 8 | 13 | 18 | 23) {
                    b == b'-'
                } else {
                    b.is_ascii_hexdigit()
                }
            })
        {
            return Err(Error::Invalid("Invalid verification proof"));
        }
        Ok(())
    }
}
impl Start {
    pub fn normalize(&mut self) -> Result<()> {
        self.value = self.value.trim().to_string();
        if self.value.is_empty() || self.value.encode_utf16().count() > 254 {
            return Err(Error::Invalid("Invalid delivery address"));
        }
        let valid = match self.kind {
            Medium::Phone => {
                self.value.retain(|c| !" ().-".contains(c));
                self.value.strip_prefix('+').is_some_and(|s| {
                    (7..=15).contains(&s.len())
                        && !s.starts_with('0')
                        && s.bytes().all(|b| b.is_ascii_digit())
                })
            }
            Medium::Email => {
                self.value = self.value.to_lowercase();
                !self.value.chars().any(char::is_whitespace)
                    && self.value.split_once('@').is_some_and(|(u, d)| {
                        !u.is_empty()
                            && !d.contains('@')
                            && d.chars()
                                .skip(1)
                                .collect::<String>()
                                .split_once('.')
                                .is_some_and(|(_, tail)| !tail.is_empty())
                    })
            }
        };
        if !valid {
            return Err(Error::Conflict(
                "invalid_contact",
                "Invalid delivery address".into(),
            ));
        }
        Ok(())
    }
}
#[derive(Serialize, Deserialize)]
pub enum Action {
    Read,
    Update(Patch),
    Start(Start),
    Confirm(Confirm),
}
#[derive(Serialize, Deserialize)]
pub struct Operation {
    pub account: Account,
    pub primary: Primary,
    /// Used until the account saves its own preferences.
    pub initial: Settings,
    pub action: Action,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preferences {
    #[serde(flatten)]
    pub settings: Settings,
    pub primary_email: Option<String>,
    pub primary_phone: Option<String>,
    pub methods: Vec<Method>,
    pub default_method: Option<Method>,
}
impl Settings {
    /// Preferences of an account that has not saved any, by kind alone. Guardians
    /// keep their push consent on the guardian record, so only teachers start with
    /// it here. `services::notifications::messaging::initial` reads that record.
    pub fn initial(kind: Kind) -> Self {
        Self {
            push_enabled: kind == Kind::Teacher,
            ..Self::default()
        }
    }
    pub fn apply(&mut self, q: Patch, p: &Primary) -> Result<()> {
        for (source, primary, custom) in [
            (q.email_source, &p.email, &self.custom_email),
            (q.phone_source, &p.phone, &self.custom_phone),
        ] {
            match source {
                Some(Source::UseSignIn) if primary.is_none() => {
                    return Err(Error::Conflict(
                        "messaging_primary_required",
                        "Select a verified sign-in contact".into(),
                    ));
                }
                Some(Source::Custom) if custom.is_none() => {
                    return Err(Error::Conflict(
                        "verification_required",
                        "Verify the custom contact first".into(),
                    ));
                }
                _ => (),
            }
        }
        if q.phone_method
            .is_some_and(|m| m != Method::SchoolDefault && !p.methods.contains(&m))
        {
            return Err(Error::Conflict(
                "method_unavailable",
                "Selected phone method unavailable".into(),
            ));
        }
        self.locale = q.locale.or(self.locale);
        self.phone_method = q.phone_method.unwrap_or(self.phone_method);
        self.email_source = q.email_source.unwrap_or(self.email_source);
        self.phone_source = q.phone_source.unwrap_or(self.phone_source);
        self.email_enabled = q.email_enabled.unwrap_or(self.email_enabled);
        self.phone_enabled = q.phone_enabled.unwrap_or(self.phone_enabled);
        self.push_enabled = q.push_enabled.unwrap_or(self.push_enabled);
        Ok(())
    }
    pub fn verify(&mut self, kind: Medium, value: String) {
        match kind {
            Medium::Email => {
                self.email_source = Source::Custom;
                self.custom_email = Some(value)
            }
            Medium::Phone => {
                self.phone_source = Source::Custom;
                self.custom_phone = Some(value)
            }
        }
    }
}
#[derive(Serialize, Deserialize)]
pub struct Challenge {
    pub challenge: String,
    pub kind: Medium,
    pub destination: String,
    pub code: String,
    pub locale: Language,
}
#[derive(Serialize, Deserialize)]
pub enum Outcome {
    Preferences(Preferences),
    Pending(Challenge),
    Rejected,
}
