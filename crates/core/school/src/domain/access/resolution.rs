use super::*;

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
