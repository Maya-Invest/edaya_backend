use super::*;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateOperator {
    pub request_id: String,
    pub email: String,
    pub permissions: Vec<String>,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Inspect {
    pub request_id: String,
    pub email: String,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Revoke {
    pub request_id: String,
    pub subject_id: SubjectId,
    pub reason: String,
}
fn validate(value: &str) -> Result<()> {
    if value.is_empty() || value.encode_utf16().count() > 200 {
        return Err(Error::Invalid("Invalid identifier"));
    }
    Ok(())
}
impl Inspect {
    pub fn validate(&mut self) -> Result<()> {
        self.request_id = self.request_id.trim().into();
        validate(&self.request_id)?;
        let invalid = Error::Invalid("Invalid email address");
        let (user, domain) = self.email.split_once('@').ok_or(invalid.clone())?;
        if self.email.len() > 254
            || user.is_empty()
            || user.starts_with('.')
            || user.ends_with('.')
            || user.contains("..")
            || !user
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.+-'".contains(&b))
            || !domain.rsplit_once('.').is_some_and(|(_, tld)| {
                tld.len() >= 2 && tld.bytes().all(|b| b.is_ascii_alphabetic())
            })
            || !domain.split('.').all(|s| {
                !s.is_empty()
                    && !s.starts_with('-')
                    && !s.ends_with('-')
                    && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
        {
            return Err(invalid);
        }
        Ok(())
    }
}
impl Revoke {
    pub fn validate(&mut self) -> Result<()> {
        self.request_id = self.request_id.trim().into();
        self.reason = self.reason.trim().into();
        validate(&self.request_id)?;
        validate(self.subject_id.as_str())?;
        if !(3..=1000).contains(&self.reason.encode_utf16().count()) {
            return Err(Error::Invalid("Invalid reason"));
        }
        Ok(())
    }
}
#[derive(Serialize, Deserialize)]
pub struct Identifier {
    pub kind: messaging::Medium,
    pub value: String,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Diagnostics {
    pub subject_id: SubjectId,
    pub email: String,
    pub status: String,
    pub identifiers: Vec<Identifier>,
    pub totp_enabled: bool,
    pub active_sessions: u64,
    #[serde(default)]
    pub linked_school_ids: Vec<SchoolId>,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub id: String,
    pub actor_id: SubjectId,
    pub resource_id: SubjectId,
    pub reason: String,
    pub created_at: Instant,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Revoked {
    pub event_id: String,
    pub audit_projection_pending: bool,
}
#[derive(Serialize, Deserialize)]
pub enum Prepared {
    Create(CreateOperator),
    Completed(Option<Diagnostics>),
    Lookup(Inspect),
    Revoke {
        command: Revoke,
        operator: SubjectId,
    },
}
