use crate::{Sql, Store, common::encode};
use edaya_school::domain::academics::academic;
use edaya_school::domain::{academics::catalog::StaffMember, access::*, onboarding::Preset, *};
use edaya_school::ports::access::{Access, Member};
use serde::de::DeserializeOwned;
use uuid::Uuid;

pub(in crate::school) fn seed(db: &impl Sql, school: &School) -> Result<()> {
    if !db
        .documents("SELECT id AS doc FROM permission_profiles LIMIT 1", &[])?
        .is_empty()
    {
        return Ok(());
    }
    #[derive(serde::Deserialize)]
    struct Template {
        id: String,
        name: String,
        description: String,
        permissions: Vec<String>,
    }
    let templates: Vec<Template> = serde_json::from_str(include_str!(
        "../../../../../../data/catalogs/permission-presets.json"
    ))
    .map_err(|_| Error::Storage)?;
    for t in templates {
        let r = Role {
            id: Uuid::new_v4().to_string(),
            school_id: school.id.clone(),
            short_name: academic::short_name(&t.name, None)?,
            name: t.name,
            description: Some(t.description),
            permissions: t.permissions,
            source_key: Some(t.id.clone()),
            created_at: school.created_at,
            updated_at: school.created_at,
        };
        db.execute(
            "INSERT INTO permission_profiles(id,source,doc) VALUES(?,?,?)",
            &[&r.id, &t.id, &encode(&r)?],
        )?;
    }
    Ok(())
}

pub(in crate::school) fn preset(
    store: &Store<impl Sql>,
    staff: &StaffMember,
    year: &YearId,
    preset: &Preset,
) -> Result<()> {
    let role = store
        .roles()?
        .into_iter()
        .find(|r| r.source_key.as_ref() == Some(&preset.id))
        .ok_or_else(|| {
            Error::Conflict(
                "STAFF_INVITE_INVALID_ROLE",
                "No permission profile for invite role".into(),
            )
        })?;
    let rules: Rules = serde_json::from_str(include_str!(
        "../../../../../../data/catalogs/permissions.json"
    ))
    .map_err(|_| Error::Storage)?;
    let at = staff.created_at;
    let binding = Binding {
        id: Uuid::new_v4().to_string(),
        staff_id: staff.id.clone(),
        school_id: staff.school_id.clone(),
        academic_year_id: year.clone(),
        profile_id: role.id.clone(),
        custom_scopes: rules.preset_scopes(&role)?,
        use_default_scopes: false,
        sort_order: 0,
        warnings: vec![],
        created_at: at,
        updated_at: at,
    };
    let mut state = State {
        bindings: vec![binding],
        ..Default::default()
    };
    state.resolve(&rules, &[role], "", at, |s| {
        matches!(s, Scope::School | Scope::All { .. })
    })?;
    store.save_state(&staff.id, year, &State::default(), &state)
}

impl<D: Sql> Store<D> {
    fn access_rows<T: DeserializeOwned>(
        &self,
        table: &'static str,
        key: Member<'_>,
        order: &'static str,
    ) -> Result<Vec<T>> {
        let (staff, year) = key.map_or(("", ""), |(id, y)| (id.as_str(), y.as_str()));
        self.query(
            &format!(
                "SELECT doc FROM {table} WHERE (?1='' OR (staff=?1 AND year=?2)) ORDER BY {order}"
            ),
            &[staff, year],
        )
    }
}

impl<D: Sql> Access for Store<D> {
    fn roles(&self) -> Result<Vec<Role>> {
        self.query("SELECT doc FROM permission_profiles ORDER BY id", &[])
    }
    fn role_bindings(&self, k: Member<'_>) -> Result<Vec<Binding>> {
        self.access_rows("permission_bindings", k, "id")
    }
    fn manuals(&self, k: Member<'_>) -> Result<Vec<Manual>> {
        self.access_rows("permission_manuals", k, "id")
    }
    fn scope_defaults(&self, k: Member<'_>) -> Result<Vec<Defaults>> {
        self.access_rows("permission_defaults", k, "id")
    }
    fn resolved(&self, k: Member<'_>) -> Result<Vec<Resolved>> {
        self.access_rows("permission_assignments", k, "id")
    }
    fn save_role(&self, r: &Role) -> Result<()> {
        let source = r
            .source_key
            .clone()
            .unwrap_or_else(|| format!("custom:{}", r.id));
        self.0.execute("INSERT INTO permission_profiles(id,source,doc) VALUES(?,?,?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&r.id,&source,&encode(r)?])
    }
    fn delete_role(&self, id: &str) -> Result<()> {
        self.0
            .execute("DELETE FROM permission_profiles WHERE id=?", &[id])
    }
    fn save_state(
        &self,
        staff: &ActorId,
        year: &YearId,
        before: &State,
        after: &State,
    ) -> Result<()> {
        let staff = staff.as_str();
        let year = year.as_str();
        // The command runs inside the same transaction as staff authentication.
        for r in &before.grants {
            if !after.grants.iter().any(|g| g.id == r.id) {
                self.0.execute(
                    "DELETE FROM permission_assignments WHERE id=? AND staff=? AND year=?",
                    &[&r.id, staff, year],
                )?;
            }
        }
        for b in &before.bindings {
            if !after.bindings.iter().any(|v| v.id == b.id) {
                self.0.execute(
                    "DELETE FROM permission_bindings WHERE id=? AND staff=? AND year=?",
                    &[&b.id, staff, year],
                )?;
            }
        }
        for m in &before.manuals {
            if !after.manuals.iter().any(|v| v.id == m.id) {
                self.0.execute(
                    "DELETE FROM permission_manuals WHERE id=? AND staff=? AND year=?",
                    &[&m.id, staff, year],
                )?;
            }
        }
        if let Some(row) = &after.defaults
            && before.defaults != after.defaults
        {
            self.0.execute("INSERT INTO permission_defaults(id,staff,year,doc) VALUES(?,?,?,?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&row.id,staff,year,&encode(row)?])?;
        }
        for b in after
            .bindings
            .iter()
            .filter(|v| !before.bindings.contains(v))
        {
            self.0.execute("INSERT INTO permission_bindings(id,staff,year,profile,doc) VALUES(?,?,?,?,?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&b.id,staff,year,&b.profile_id,&encode(b)?])?;
        }
        for m in after.manuals.iter().filter(|v| !before.manuals.contains(v)) {
            self.0.execute("INSERT INTO permission_manuals(id,staff,year,doc) VALUES(?,?,?,?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&m.id,staff,year,&encode(m)?])?;
        }
        for r in after.grants.iter().filter(|v| !before.grants.contains(v)) {
            self.0.execute("INSERT INTO permission_assignments(id,staff,year,permission,status,doc) VALUES(?,?,?,?,?,json_set(?,'$.source','manual')) ON CONFLICT(id) DO UPDATE SET permission=excluded.permission,status=excluded.status,doc=excluded.doc",&[&r.id,staff,year,&r.permission,&r.status,&encode(r)?])?;
        }
        Ok(())
    }
}
