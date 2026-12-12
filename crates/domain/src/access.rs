//! A binding is a user's selection. Only resolved grants convey authority.
use crate::*;
use std::collections::{HashMap, HashSet};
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
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "crate::serialize_instant")]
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
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "crate::serialize_instant")]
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
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "crate::serialize_instant")]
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
        serialize_with = "crate::people::optional_instant"
    )]
    pub starts_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub ends_at: Option<Instant>,
    pub status: String,
    #[serde(default)]
    pub custom_scopes: Vec<Scope>,
    pub use_default_scopes: bool,
    #[serde(default)]
    pub warnings: Vec<Warning>,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub updated_at: Instant,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Resolved {
    pub id: String,
    pub school_id: SchoolId,
    pub staff_id: ActorId,
    pub academic_year_id: YearId,
    pub permission: String,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub starts_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub ends_at: Option<Instant>,
    pub status: String,
    pub scopes: Vec<Scope>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_manual_assignment_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_profile_binding_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_profile_id: Option<String>,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub updated_at: Instant,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Warning {
    pub permission: String,
    pub reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner_profile_id: Option<String>,
}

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
        serialize_with = "crate::people::optional_instant"
    )]
    pub starts_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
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

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Selections {
    pub academic_year_id: YearId,
    #[serde(default)]
    pub scopes: Vec<Scope>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Render {
    pub academic_year_id: YearId,
    pub items: Vec<Item>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Item {
    pub permission: String,
    pub scopes: Vec<Scope>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DisplayScope {
    pub scope: Scope,
    pub label: String,
    pub missing: bool,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DisplayItem {
    pub permission: String,
    pub scopes: Vec<DisplayScope>,
}

#[derive(Serialize, Default)]
pub struct Report {
    pub changes: Vec<Change>,
    pub warnings: Vec<Notice>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Notice {
    pub staff_id: ActorId,
    pub academic_year_id: YearId,
    pub staff_name: String,
    pub assignment_id: String,
    #[serde(flatten)]
    pub warning: Warning,
}
#[derive(Default, Clone)]
pub struct State {
    pub bindings: Vec<Binding>,
    pub manuals: Vec<Manual>,
    pub defaults: Option<Defaults>,
    pub grants: Vec<Resolved>,
}

pub fn invalid() -> Error {
    Error::Conflict(
        "PERMISSION_SCOPE_INVALID",
        "Invalid permission scopes".into(),
    )
}
pub fn unknown() -> Error {
    Error::Conflict(
        "UNKNOWN_PERMISSION_PROFILE",
        "Unknown permission profile".into(),
    )
}
pub fn grain(s: &Scope) -> Option<&str> {
    match s {
        Scope::ClassGroup { .. } => Some("class_group"),
        Scope::GradeLevel { .. } => Some("grade_level"),
        Scope::Subject { .. } => Some("subject"),
        Scope::Student { .. } => Some("student"),
        Scope::All { grain }
            if matches!(
                grain.as_str(),
                "class_group" | "grade_level" | "subject" | "student"
            ) =>
        {
            Some(grain)
        }
        _ => None,
    }
}
pub fn unique<T: Eq + std::hash::Hash>(list: &[T]) -> bool {
    let mut seen = HashSet::new();
    list.iter().all(|s| seen.insert(s))
}
pub fn selections(scopes: &[Scope]) -> Result<()> {
    if !unique(scopes) || scopes.iter().any(|s| grain(s).is_none()) {
        return Err(Error::Invalid("Expected unique resource selections"));
    }
    Ok(())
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
    fn resolve(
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
impl Warning {
    fn new(permission: &str, reason: &str, owner: Option<&String>) -> Self {
        Self {
            permission: permission.into(),
            reason: reason.into(),
            owner_profile_id: owner.cloned(),
        }
    }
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
impl Resolved {
    fn equivalent(&self, other: &Self) -> bool {
        self.permission == other.permission
            && self.scopes.len() == other.scopes.len()
            && self.scopes.iter().all(|s| other.scopes.contains(s))
    }
    pub fn unchanged(&self, other: &Self) -> bool {
        self.id == other.id
            && self.equivalent(other)
            && self.status == other.status
            && self.starts_at == other.starts_at
            && self.ends_at == other.ends_at
            && self.source_profile_id == other.source_profile_id
            && self.source_profile_binding_id == other.source_profile_binding_id
            && self.source_manual_assignment_id == other.source_manual_assignment_id
    }
    pub fn from_binding(b: &Binding, permission: &str, scopes: Vec<Scope>, at: Instant) -> Self {
        Self {
            id: format!("ppg:{}:{permission}", b.id),
            staff_id: b.staff_id.clone(),
            school_id: b.school_id.clone(),
            academic_year_id: b.academic_year_id.clone(),
            permission: permission.into(),
            scopes,
            status: "active".into(),
            starts_at: None,
            ends_at: None,
            source_profile_id: Some(b.profile_id.clone()),
            source_profile_binding_id: Some(b.id.clone()),
            source_manual_assignment_id: None,
            created_at: at,
            updated_at: at,
        }
    }
    fn from_manual(m: &Manual, scopes: Vec<Scope>, at: Instant) -> Self {
        Self {
            id: format!("mpg:{}", m.id),
            staff_id: m.staff_id.clone(),
            school_id: m.school_id.clone(),
            academic_year_id: m.academic_year_id.clone(),
            permission: m.permission.clone(),
            scopes,
            status: m.status.clone(),
            starts_at: m.starts_at,
            ends_at: m.ends_at,
            source_profile_id: None,
            source_profile_binding_id: None,
            source_manual_assignment_id: Some(m.id.clone()),
            created_at: at,
            updated_at: at,
        }
    }
    fn change(&self, name: &str, change: &str, before: &[Scope], after: &[Scope]) -> Change {
        Change {
            staff_id: self.staff_id.clone(),
            staff_name: name.into(),
            academic_year_id: self.academic_year_id.clone(),
            permission: self.permission.clone(),
            change: change.into(),
            before_scopes: before.to_vec(),
            after_scopes: after.to_vec(),
        }
    }
}
impl State {
    pub fn reorder(&mut self, ids: &[String], at: Instant) -> Result<()> {
        let mismatch = || {
            Error::Conflict(
                "PERMISSION_PROFILE_REORDER_MISMATCH",
                "Reorder must list each assigned profile exactly once for this year".into(),
            )
        };
        if self.bindings.len() != ids.len() || !unique(ids) {
            return Err(mismatch());
        }
        for b in &mut self.bindings {
            b.sort_order = ids
                .iter()
                .position(|id| *id == b.profile_id)
                .ok_or_else(mismatch)?;
            b.updated_at = at;
        }
        Ok(())
    }
    /// Deleting a catalog entry preserves a previously effective right only
    /// when no other binding in this year claims the same permission.
    pub fn freeze(&mut self, role: &str, remaining: &[Role], at: Instant) {
        self.bindings.retain(|b| b.profile_id != role);
        for grant in self
            .grants
            .iter()
            .filter(|g| g.source_profile_id.as_deref() == Some(role))
        {
            if self.bindings.iter().any(|b| {
                remaining
                    .iter()
                    .any(|r| r.id == b.profile_id && r.permissions.contains(&grant.permission))
            }) {
                continue;
            }
            self.manuals.push(Manual {
                id: format!("frozen:{}", grant.id),
                school_id: grant.school_id.clone(),
                staff_id: grant.staff_id.clone(),
                academic_year_id: grant.academic_year_id.clone(),
                permission: grant.permission.clone(),
                custom_scopes: grant
                    .scopes
                    .iter()
                    .filter(|s| **s != Scope::School)
                    .cloned()
                    .collect(),
                use_default_scopes: false,
                status: grant.status.clone(),
                starts_at: grant.starts_at,
                ends_at: grant.ends_at,
                warnings: vec![],
                created_at: at,
                updated_at: at,
            });
        }
    }
    pub fn check_duplicate(&self, id: &str) -> Result<()> {
        if let Some(own) = self
            .grants
            .iter()
            .find(|g| g.source_manual_assignment_id.as_deref() == Some(id))
            && self
                .grants
                .iter()
                .any(|g| g.source_profile_id.is_some() && own.equivalent(g))
        {
            return Err(Error::Conflict(
                "PROFILE_GRANT_DUPLICATE",
                "A profile already grants this permission with the same scopes".into(),
            ));
        }
        Ok(())
    }
    pub fn resolve(
        &mut self,
        rules: &Rules,
        roles: &[Role],
        name: &str,
        at: Instant,
        valid: impl Fn(&Scope) -> bool,
    ) -> Result<Report> {
        let mut claimed = HashMap::new();
        let mut report = Report::default();
        let mut desired = vec![];
        let defaults = |enabled: bool| {
            self.defaults
                .as_ref()
                .filter(|_| enabled)
                .map_or(&[][..], |d| d.scopes.as_slice())
        };
        self.bindings
            .sort_by(|a, b| (a.sort_order, &a.id).cmp(&(b.sort_order, &b.id)));
        // Priority is on the action, even when a higher priority role has no compatible selections.
        for binding in &mut self.bindings {
            let role = roles
                .iter()
                .find(|r| r.id == binding.profile_id && r.school_id == binding.school_id)
                .ok_or_else(unknown)?;
            binding.warnings.clear();
            for permission in &role.permissions {
                if let Some(owner) = claimed.get(permission.as_str()) {
                    binding
                        .warnings
                        .push(Warning::new(permission, "shadowed", Some(owner)));
                    continue;
                }
                claimed.insert(permission.as_str(), role.id.clone());
                let scopes = rules.policy(permission)?.resolve(
                    permission,
                    &binding.custom_scopes,
                    defaults(binding.use_default_scopes),
                    &mut binding.warnings,
                    &valid,
                );
                if !scopes.is_empty() {
                    desired.push(Resolved::from_binding(binding, permission, scopes, at))
                }
            }
        }
        for m in &mut self.manuals {
            m.warnings.clear();
            let scopes = rules.policy(&m.permission)?.resolve(
                &m.permission,
                &m.custom_scopes,
                defaults(m.use_default_scopes),
                &mut m.warnings,
                &valid,
            );
            if !scopes.is_empty() {
                desired.push(Resolved::from_manual(m, scopes, at))
            }
        }
        for grant in &mut desired {
            match self.grants.iter().find(|g| g.id == grant.id) {
                None => report
                    .changes
                    .push(grant.change(name, "added", &[], &grant.scopes)),
                Some(old) if grant.unchanged(old) => *grant = old.clone(),
                Some(old) => {
                    grant.created_at = old.created_at;
                    if old.permission != grant.permission {
                        report
                            .changes
                            .push(old.change(name, "removed", &old.scopes, &[]));
                        report
                            .changes
                            .push(grant.change(name, "added", &[], &grant.scopes));
                    } else {
                        report.changes.push(grant.change(
                            name,
                            "changed",
                            &old.scopes,
                            &grant.scopes,
                        ))
                    }
                }
            }
        }
        for old in self
            .grants
            .iter()
            .filter(|old| !desired.iter().any(|g| g.id == old.id))
        {
            report
                .changes
                .push(old.change(name, "removed", &old.scopes, &[]))
        }
        for (id, staff, year, warnings) in self
            .bindings
            .iter()
            .map(|b| (&b.id, &b.staff_id, &b.academic_year_id, &b.warnings))
            .chain(
                self.manuals
                    .iter()
                    .map(|m| (&m.id, &m.staff_id, &m.academic_year_id, &m.warnings)),
            )
        {
            report.warnings.extend(warnings.iter().map(|w| Notice {
                staff_id: staff.clone(),
                academic_year_id: year.clone(),
                staff_name: name.into(),
                assignment_id: id.clone(),
                warning: w.clone(),
            }))
        }
        self.grants = desired;
        Ok(report)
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
