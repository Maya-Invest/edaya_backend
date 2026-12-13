use super::*;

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
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub starts_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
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
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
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
impl Warning {
    pub(super) fn new(permission: &str, reason: &str, owner: Option<&String>) -> Self {
        Self {
            permission: permission.into(),
            reason: reason.into(),
            owner_profile_id: owner.cloned(),
        }
    }
}
impl Resolved {
    pub(super) fn equivalent(&self, other: &Self) -> bool {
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
    pub(super) fn from_manual(m: &Manual, scopes: Vec<Scope>, at: Instant) -> Self {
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
    pub(super) fn change(
        &self,
        name: &str,
        change: &str,
        before: &[Scope],
        after: &[Scope],
    ) -> Change {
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
