use crate::domain::*;

#[derive(Deserialize, Serialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Access {
    Read,
    Write,
}

#[derive(Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Client {
    pub id: String,
    pub school_id: SchoolId,
    pub client_id: String,
    pub access_class: Access,
    pub action_scopes: Vec<String>,
    pub revision: u32,
    pub key_prefix: String,
    pub created_by_subject_id: SubjectId,
    #[serde(serialize_with = "serialize_instant")]
    pub created_at: Instant,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "edaya_kernel::optional_instant"
    )]
    pub expires_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "edaya_kernel::optional_instant"
    )]
    pub revoked_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "edaya_kernel::optional_instant"
    )]
    pub last_used_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "edaya_kernel::optional_instant"
    )]
    pub last_failure_at: Option<Instant>,
    pub request_count: u64,
    pub failure_count: u64,
    pub is_active: bool,
    pub spark_managed: bool,
}

impl Client {
    pub fn refresh(&mut self, now: Instant) {
        self.is_active = self.revoked_at.is_none() && self.expires_at.is_none_or(|t| t > now);
        self.spark_managed = self.client_id.eq_ignore_ascii_case("edaya-spark")
    }

    pub fn check(&self, revision: u32) -> Result<()> {
        unmanaged(&self.client_id)?;
        if revision != self.revision {
            return Err(Error::Conflict(
                "ADMIN_REVISION_CONFLICT",
                "Integration changed. Reload before saving.".into(),
            ));
        }
        Ok(())
    }
}

pub fn unmanaged(client_id: &str) -> Result<()> {
    if client_id.eq_ignore_ascii_case("edaya-spark") {
        return Err(Error::Conflict(
            "SPARK_CREDENTIAL_HANDOFF_BLOCKED",
            "Managed Spark credentials require the Spark vault handoff and qualification".into(),
        ));
    }
    Ok(())
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Create {
    pub request_id: String,
    pub school_id: SchoolId,
    pub client_id: String,
    pub access_class: Access,
    pub action_scopes: Vec<String>,
    pub expires_at: Option<Instant>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Edit {
    pub request_id: String,
    pub id: String,
    pub revision: u32,
    pub reason: String,
    pub access_class: Access,
    pub action_scopes: Vec<String>,
    pub expires_at: Option<Instant>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Change {
    pub request_id: String,
    pub id: String,
    pub revision: u32,
    pub reason: String,
}

#[derive(Serialize)]
pub enum Command {
    Create(Create),
    Edit(Edit),
    Rotate(Change),
    Revoke(Change),
}

impl Command {
    pub fn validate(&mut self) -> Result<()> {
        let invalid = Error::Invalid("Invalid integration command");
        let (key, id, reason) = match self {
            Self::Create(v) => {
                if v.client_id.len() > 64
                    || !v
                        .client_id
                        .as_bytes()
                        .first()
                        .is_some_and(u8::is_ascii_alphanumeric)
                    || !v
                        .client_id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
                    || v.school_id.as_str().encode_utf16().count() > 200
                    || v.action_scopes.is_empty()
                {
                    return Err(invalid);
                }
                (&mut v.request_id, None, None)
            }
            Self::Edit(v) => {
                if v.action_scopes.is_empty() {
                    return Err(invalid);
                }
                (&mut v.request_id, Some(&mut v.id), Some(&mut v.reason))
            }
            Self::Rotate(v) | Self::Revoke(v) => {
                (&mut v.request_id, Some(&mut v.id), Some(&mut v.reason))
            }
        };
        for input in std::iter::once(key).chain(id) {
            *input = input.trim().into();
            if input.is_empty() || input.encode_utf16().count() > 200 {
                return Err(invalid);
            }
        }
        if let Some(reason) = reason {
            *reason = reason.trim().into();
            if !(3..=1000).contains(&reason.encode_utf16().count()) {
                return Err(invalid);
            }
        }
        Ok(())
    }

    pub fn action(&self) -> &'static str {
        match self {
            Self::Create(_) => "platform.integration.create",
            Self::Edit(_) => "platform.integration.update",
            Self::Revoke(_) => "platform.integration.revoke",
            Self::Rotate(_) => "platform.integration.rotate",
        }
    }

    pub fn request(&self) -> &str {
        match self {
            Self::Create(q) => &q.request_id,
            Self::Edit(q) => &q.request_id,
            Self::Revoke(q) | Self::Rotate(q) => &q.request_id,
        }
    }

    pub fn reason(&self) -> Option<&str> {
        match self {
            Self::Edit(q) => Some(&q.reason),
            Self::Revoke(q) => Some(&q.reason),
            _ => None,
        }
    }

    pub fn secret(&self) -> bool {
        matches!(self, Self::Create(_) | Self::Rotate(_))
    }
}

pub struct Key {
    pub plaintext: String,
    pub prefix: String,
    pub digest: String,
}

pub struct ResultRow {
    pub row: Client,
    pub key: Option<String>,
}

pub fn integration_allows(client: Access, permission: Option<Access>) -> bool {
    matches!(permission, Some(Access::Read))
        || client == Access::Write && permission == Some(Access::Write)
}
