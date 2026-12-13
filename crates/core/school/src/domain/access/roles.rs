use super::*;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Rules {
    pub items: Vec<Definition>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Definition {
    pub permission: String,
    pub staff_assignable: bool,
    pub scope_policy: Policy,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Policy {
    pub mode: String,
    #[serde(default)]
    pub allowed_kinds: Vec<String>,
    #[serde(default)]
    pub subject_class_required: bool,
    #[serde(default)]
    pub allow_all: bool,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Role {
    pub id: String,
    pub school_id: SchoolId,
    pub name: String,
    pub short_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub permissions: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_key: Option<String>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub updated_at: Instant,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Binding {
    pub id: String,
    pub school_id: SchoolId,
    pub staff_id: ActorId,
    pub academic_year_id: YearId,
    pub profile_id: String,
    #[serde(default)]
    pub custom_scopes: Vec<Scope>,
    pub use_default_scopes: bool,
    #[serde(default)]
    pub warnings: Vec<Warning>,
    pub sort_order: usize,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub updated_at: Instant,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Defaults {
    pub id: String,
    pub school_id: SchoolId,
    pub staff_id: ActorId,
    pub academic_year_id: YearId,
    #[serde(default)]
    pub scopes: Vec<Scope>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub updated_at: Instant,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Manual {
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
    pub status: String,
    #[serde(default)]
    pub custom_scopes: Vec<Scope>,
    pub use_default_scopes: bool,
    #[serde(default)]
    pub warnings: Vec<Warning>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub updated_at: Instant,
}
impl Rules {
    pub fn policy(&self, action: &str) -> Result<&Policy> {
        self.items
            .iter()
            .find(|d| d.permission == action && d.staff_assignable)
            .map(|d| &d.scope_policy)
            .ok_or_else(invalid)
    }
}
impl Policy {
    fn allows(&self, s: &Scope) -> bool {
        if self.mode == "none" {
            return *s == Scope::School;
        }
        let Some(g) = grain(s) else { return false };
        self.mode == "resources"
            && self.allowed_kinds.iter().any(|k| k == g)
            && (!matches!(s, Scope::All { .. }) || self.allow_all)
            && !(self.subject_class_required
                && g == "subject"
                && !matches!(
                    s,
                    Scope::Subject {
                        class_group_id: Some(_),
                        ..
                    }
                ))
    }
    pub fn validate(&self, scopes: &[Scope]) -> Result<()> {
        if scopes.is_empty() || !unique(scopes) || scopes.iter().any(|s| !self.allows(s)) {
            return Err(invalid());
        }
        Ok(())
    }
    pub(super) fn resolve(
        &self,
        permission: &str,
        custom: &[Scope],
        defaults: &[Scope],
        warnings: &mut Vec<Warning>,
        valid: &impl Fn(&Scope) -> bool,
    ) -> Vec<Scope> {
        if self.mode == "none" {
            return vec![Scope::School];
        }
        let mut selected = HashSet::new();
        let candidates: Vec<_> = custom
            .iter()
            .chain(defaults)
            .filter(|s| self.allows(s) && selected.insert(*s))
            .collect();
        let mut scopes = vec![];
        for &s in &candidates {
            if !matches!(s, Scope::All { .. })
                && candidates
                    .iter()
                    .any(|c| matches!(c, Scope::All { .. }) && grain(c) == grain(s))
            {
                continue;
            }
            if valid(s) {
                scopes.push(s.clone())
            } else {
                warnings.push(Warning::new(permission, "invalid_scope", None))
            }
        }
        if scopes.is_empty() {
            warnings.push(Warning::new(permission, "missing_scope", None))
        }
        scopes
    }
}
impl Rules {
    pub fn preset_scopes(&self, role: &Role) -> Result<Vec<Scope>> {
        let mut scopes = vec![];
        for permission in &role.permissions {
            let policy = self.policy(permission)?;
            for grain in &policy.allowed_kinds {
                if grain == "subject" && policy.subject_class_required {
                    continue;
                }
                let scope = Scope::All {
                    grain: grain.clone(),
                };
                if !scopes.contains(&scope) {
                    scopes.push(scope)
                }
            }
        }
        Ok(scopes)
    }
}
