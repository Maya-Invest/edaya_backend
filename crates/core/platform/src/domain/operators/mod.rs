pub mod accounts;
mod authorization;
pub use authorization::PlatformAccess;

use super::*;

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
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub updated_at: Instant,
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
        let permissions = operator_permissions()?;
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

fn operator_permissions() -> Result<Vec<String>> {
    let catalog: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../data/catalogs/permissions.json"
    ))
    .map_err(|_| Error::Storage)?;
    catalog["items"]
        .as_array()
        .ok_or(Error::Storage)?
        .iter()
        .filter(|p| {
            p["scopePolicy"]["mode"] == "platform" && p["permission"] != "PLATFORM_REGISTER_SCHOOL"
        })
        .map(|p| {
            p["permission"]
                .as_str()
                .map(str::to_owned)
                .ok_or(Error::Storage)
        })
        .collect()
}
pub(crate) fn validate_permissions(input: &[String]) -> Result<()> {
    let allowed = operator_permissions()?;
    if input.iter().any(|permission| !allowed.contains(permission)) {
        return Err(Error::Invalid("Invalid platform permission"));
    }
    Ok(())
}
