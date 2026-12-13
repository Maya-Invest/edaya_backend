use super::*;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub staff_id: ActorId,
    pub academic_year_id: YearId,
    pub staff_name: String,
    pub permission: String,
    pub change: String,
    pub before_scopes: Vec<Scope>,
    pub after_scopes: Vec<Scope>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Assign {
    pub id: String,
    pub school_id: SchoolId,
    pub staff_id: ActorId,
    pub academic_year_id: YearId,
    pub permission: String,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub starts_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub ends_at: Option<Instant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default)]
    pub custom_scopes: Vec<Scope>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_default_scopes: Option<bool>,
    #[serde(default)]
    pub preview_only: bool,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Apply {
    pub staff_id: ActorId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub academic_year_id: Option<YearId>,
    pub profile_id: String,
    #[serde(default)]
    pub custom_scopes: Vec<Scope>,
    pub use_default_scopes: bool,
    #[serde(default)]
    pub preview_only: bool,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Configure {
    pub id: String,
    pub school_id: SchoolId,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub preview_only: bool,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Select {
    pub staff_id: ActorId,
    pub academic_year_id: YearId,
    #[serde(default)]
    pub scopes: Vec<Scope>,
    #[serde(default)]
    pub preview_only: bool,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Reorder {
    pub staff_id: ActorId,
    pub academic_year_id: YearId,
    pub profile_ids: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Detach {
    pub staff_id: ActorId,
    pub academic_year_id: YearId,
    pub profile_id: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Revoke {
    pub assignment_id: String,
}
impl Configure {
    pub fn role(self, old: Option<&Role>, rules: &Rules, at: Instant) -> Result<Role> {
        if self.id.trim().is_empty()
            || self.name.trim().is_empty()
            || self
                .description
                .as_ref()
                .is_some_and(|s| s.trim().is_empty())
            || !unique(&self.permissions)
            || self.permissions.iter().any(|p| rules.policy(p).is_err())
        {
            return Err(Error::Invalid("Invalid permission profile"));
        }
        let short_name = academic::short_name(
            self.name.trim(),
            self.short_name
                .as_deref()
                .or_else(|| old.map(|r| r.short_name.as_str())),
        )?;
        Ok(Role {
            id: self.id.trim().into(),
            school_id: self.school_id,
            name: self.name.trim().into(),
            short_name,
            description: self.description.map(|s| s.trim().into()),
            permissions: self.permissions,
            source_key: old.and_then(|r| r.source_key.clone()),
            created_at: old.map_or(at, |r| r.created_at),
            updated_at: at,
        })
    }
}
impl Assign {
    pub fn manual(self, old: Option<&Manual>, rules: &Rules, at: Instant) -> Result<Manual> {
        if old.is_some_and(|o| {
            o.staff_id != self.staff_id
                || o.academic_year_id != self.academic_year_id
                || o.school_id != self.school_id
        }) {
            return Err(Error::Conflict(
                "PERMISSION_ASSIGNMENT_TARGET_LOCKED",
                "An existing assignment cannot be moved to another staff member or year".into(),
            ));
        }
        let status = self.status.unwrap_or_else(|| "active".into());
        if self.id.trim().is_empty()
            || !matches!(status.as_str(), "active" | "inactive" | "expired")
            || self.starts_at.zip(self.ends_at).is_some_and(|(a, b)| b < a)
        {
            return Err(Error::Invalid("Invalid permission assignment"));
        }
        let policy = rules.policy(&self.permission)?;
        if policy.mode == "none" && !self.custom_scopes.is_empty() {
            return Err(Error::Invalid(
                "Unscoped permissions do not accept selections",
            ));
        }
        for scope in &self.custom_scopes {
            policy.validate(std::slice::from_ref(scope))?
        }
        Ok(Manual {
            id: self.id,
            school_id: self.school_id,
            staff_id: self.staff_id,
            academic_year_id: self.academic_year_id,
            permission: self.permission,
            status,
            starts_at: self.starts_at,
            ends_at: self.ends_at,
            custom_scopes: self.custom_scopes,
            use_default_scopes: policy.mode != "none" && self.use_default_scopes.unwrap_or(true),
            warnings: vec![],
            created_at: old.map_or(at, |r| r.created_at),
            updated_at: at,
        })
    }
}
