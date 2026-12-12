//! The caller supplies a single school transaction for edits, re-resolution
//! and replacement of effective grants. Preview paths never invoke a write port.
use crate::people::Registry;
use edaya_authorization::Actor;
use edaya_domain::{
    access::*,
    catalog::{Grade, StaffMember},
    teaching::Subject,
    *,
};
use std::collections::HashMap;

pub type Member<'a> = Option<(&'a ActorId, &'a YearId)>;
pub trait Access: Registry {
    fn roles(&self) -> Result<Vec<Role>>;
    fn role_bindings(&self, key: Member<'_>) -> Result<Vec<Binding>>;
    fn manuals(&self, key: Member<'_>) -> Result<Vec<Manual>>;
    fn scope_defaults(&self, key: Member<'_>) -> Result<Vec<Defaults>>;
    fn resolved(&self, key: Member<'_>) -> Result<Vec<Resolved>>;
    fn save_role(&self, row: &Role) -> Result<()>;
    fn delete_role(&self, id: &str) -> Result<()>;
    fn save_state(
        &self,
        staff: &ActorId,
        year: &YearId,
        before: &State,
        after: &State,
    ) -> Result<()>;
}

struct Targets {
    classes: Vec<Class>,
    grades: Vec<Grade>,
    subjects: Vec<Subject>,
    students: HashMap<StudentId, String>,
}
impl Targets {
    fn load<'s>(
        repo: &impl Access,
        school: &SchoolId,
        year: &YearId,
        scopes: impl Iterator<Item = &'s Scope>,
    ) -> Result<Self> {
        if !repo.has_year(year)? {
            return Err(Error::Conflict(
                "PERMISSION_SCOPE_YEAR_INVALID",
                "Academic year belongs to a different school or does not exist".into(),
            ));
        }
        let mut students = HashMap::new();
        let mut groups = false;
        let mut grades = false;
        let mut subjects = false;
        for scope in scopes {
            match scope {
                Scope::Student { student_id } if !students.contains_key(student_id) => {
                    if let Some(s) = repo
                        .registered_student(student_id)?
                        .filter(|s| s.school_id == *school)
                    {
                        students.insert(
                            student_id.clone(),
                            format!("{} {}", s.first_name, s.last_name),
                        );
                    }
                }
                Scope::Subject {
                    subject_id,
                    class_group_id,
                    ..
                } => {
                    grades = true;
                    groups |= class_group_id.is_some();
                    subjects |= subject_id.is_some();
                }
                Scope::ClassGroup { .. } => groups = true,
                Scope::GradeLevel { .. } => grades = true,
                _ => {}
            }
        }
        Ok(Self {
            students,
            classes: if groups {
                repo.classes()?
                    .into_iter()
                    .filter(|v| v.school_id == *school && v.academic_year_id == *year)
                    .collect()
            } else {
                vec![]
            },
            grades: if grades {
                repo.grades()?
                    .into_iter()
                    .filter(|v| v.school_id == *school)
                    .collect()
            } else {
                vec![]
            },
            subjects: if subjects {
                repo.program(Some(year))?
                    .subjects
                    .into_iter()
                    .filter(|v| v.school_id == *school && v.academic_year_id == *year)
                    .collect()
            } else {
                vec![]
            },
        })
    }
    fn label(&self, scope: &Scope) -> Option<String> {
        let grade = |id: &GradeId| self.grades.iter().find(|v| v.id == *id);
        let group = |id: &ClassId| self.classes.iter().find(|v| v.id == *id);
        Some(match scope {
            Scope::School => "School".into(),
            Scope::All { grain } => format!("All {} resources", grain.replace('_', " ")),
            Scope::GradeLevel { grade_level_id } => grade(grade_level_id)?.name.clone(),
            Scope::ClassGroup { class_group_id } => group(class_group_id)?.name.clone(),
            Scope::Student { student_id } => self.students.get(student_id)?.clone(),
            Scope::Subject {
                grade_level_id,
                class_group_id,
                subject_id,
            } => {
                let g = grade(grade_level_id)?;
                let s = match subject_id {
                    Some(id) => self
                        .subjects
                        .iter()
                        .find(|s| s.id.as_str() == id && s.grade_level_id == g.id)?
                        .name
                        .as_str(),
                    None => "All subjects",
                };
                let c = match class_group_id {
                    Some(id) => group(id)
                        .filter(|c| c.grade_level_id == g.id)?
                        .name
                        .as_str(),
                    None => "All classes",
                };
                format!("{} / {s} / {c}", g.name)
            }
            _ => return None,
        })
    }
    fn display(&self, scopes: Vec<Scope>) -> Vec<DisplayScope> {
        scopes
            .into_iter()
            .map(|scope| {
                let value = self.label(&scope);
                DisplayScope {
                    scope,
                    missing: value.is_none(),
                    label: value.unwrap_or_else(|| "Unavailable resource".into()),
                }
            })
            .collect()
    }
}
pub fn labels(repo: &impl Access, a: &Actor, q: Selections) -> Result<Vec<DisplayScope>> {
    a.access_control(false)?;
    selections(&q.scopes)?;
    Ok(Targets::load(
        repo,
        &a.profile().school_id,
        &q.academic_year_id,
        q.scopes.iter(),
    )?
    .display(q.scopes))
}
pub fn render_grants(
    repo: &impl Access,
    a: &Actor,
    rules: &Rules,
    q: Render,
) -> Result<Vec<DisplayItem>> {
    a.access_control(false)?;
    if q.items.len() > 100 {
        return Err(Error::Invalid("Too many scope groups"));
    }
    for item in &q.items {
        rules.policy(&item.permission)?.validate(&item.scopes)?
    }
    let targets = Targets::load(
        repo,
        &a.profile().school_id,
        &q.academic_year_id,
        q.items.iter().flat_map(|i| i.scopes.iter()),
    )?;
    Ok(q.items
        .into_iter()
        .map(|item| DisplayItem {
            permission: item.permission,
            scopes: targets.display(item.scopes),
        })
        .collect())
}

struct Edit {
    staff: StaffMember,
    year: YearId,
    before: State,
    state: State,
}
pub struct Manager<'a, R> {
    repo: &'a R,
    actor: &'a Actor,
    school: School,
    roles: Vec<Role>,
    rules: Rules,
    at: Instant,
}
impl<'a, R: Access> Manager<'a, R> {
    pub fn new(repo: &'a R, actor: &'a Actor, rules: Rules, at: Instant) -> Result<Self> {
        actor.access_control(true)?;
        let school = repo.school_info()?;
        actor.require_staff(&school.id)?;
        Ok(Self {
            repo,
            actor,
            school,
            roles: repo.roles()?,
            rules,
            at,
        })
    }
    fn edit(&self, id: &ActorId, year: Option<&YearId>) -> Result<Edit> {
        let staff = self
            .repo
            .staff(id)?
            .ok_or_else(|| Error::Conflict("UNKNOWN_STAFF", format!("Unknown staff: {id}")))?;
        if staff.school_id != self.school.id || staff.account_kind != "human" {
            return Err(Error::Forbidden);
        }
        let year = match year {
            Some(y) => y.clone(),
            None => self
                .repo
                .school_years()?
                .into_iter()
                .find(|v| v.school_id == self.school.id && v.status == "published")
                .map(|v| v.id)
                .ok_or_else(|| {
                    Error::Conflict(
                        "STAFF_PROFILE_ACADEMIC_YEAR_REQUIRED",
                        "An academic year is required".into(),
                    )
                })?,
        };
        let key = Some((id, &year));
        let before = State {
            bindings: self.repo.role_bindings(key)?,
            manuals: self.repo.manuals(key)?,
            defaults: self.repo.scope_defaults(key)?.pop(),
            grants: self.repo.resolved(key)?,
        };
        Ok(Edit {
            staff,
            year,
            state: before.clone(),
            before,
        })
    }
    fn finish(
        &self,
        e: &mut Edit,
        new: &[Scope],
        manual: Option<&str>,
        preview: bool,
    ) -> Result<Report> {
        selections(new)?;
        let scopes = e
            .state
            .bindings
            .iter()
            .flat_map(|b| &b.custom_scopes)
            .chain(e.state.manuals.iter().flat_map(|b| &b.custom_scopes))
            .chain(e.state.defaults.iter().flat_map(|b| &b.scopes));
        let targets = Targets::load(self.repo, &self.school.id, &e.year, scopes)?;
        if new.iter().any(|s| targets.label(s).is_none()) {
            return Err(Error::Conflict(
                "PERMISSION_SCOPE_TARGET_INVALID",
                "Scope target is missing or belongs to another school or academic year".into(),
            ));
        }
        let name = format!("{} {}", e.staff.first_name, e.staff.last_name);
        let report = e
            .state
            .resolve(&self.rules, &self.roles, &name, self.at, |s| {
                targets.label(s).is_some()
            })?;
        for grant in &e.state.grants {
            if !e.before.grants.iter().any(|v| v.unchanged(grant)) {
                self.actor
                    .delegate_grant(&self.school, grant, &targets.classes, self.at)?;
            }
        }
        if let Some(id) = manual {
            e.state.check_duplicate(id)?
        }
        if !preview {
            self.repo
                .save_state(&e.staff.id, &e.year, &e.before, &e.state)?
        }
        Ok(report)
    }
    fn update_bindings(&self, id: &str, preview: bool, freeze: bool) -> Result<Report> {
        let mut combined = Report::default();
        for b in self
            .repo
            .role_bindings(None)?
            .into_iter()
            .filter(|b| b.profile_id == id)
        {
            let mut e = self.edit(&b.staff_id, Some(&b.academic_year_id))?;
            if freeze {
                e.state.freeze(id, &self.roles, self.at)
            }
            let report = self.finish(&mut e, &[], None, preview)?;
            combined.changes.extend(report.changes);
            combined.warnings.extend(report.warnings);
        }
        Ok(combined)
    }
    pub fn configure(&mut self, c: Configure) -> Result<(Role, Report)> {
        self.actor.require_staff(&c.school_id)?;
        let preview = c.preview_only;
        let old = self.roles.iter().find(|r| r.id == c.id.trim());
        let role = c.role(old, &self.rules, self.at)?;
        self.roles.retain(|r| r.id != role.id);
        self.roles.push(role.clone());
        if !preview {
            self.repo.save_role(&role)?
        }
        let report = self.update_bindings(&role.id, preview, false)?;
        Ok((role, report))
    }
    pub fn delete(&mut self, id: &str) -> Result<()> {
        if !self.roles.iter().any(|r| r.id == id) {
            return Err(Error::Missing);
        }
        self.roles.retain(|r| r.id != id);
        self.update_bindings(id, false, true)?;
        self.repo.delete_role(id)
    }
    pub fn apply(&self, c: Apply) -> Result<(Binding, Report)> {
        let mut e = self.edit(&c.staff_id, c.academic_year_id.as_ref())?;
        if !self
            .roles
            .iter()
            .any(|r| r.id == c.profile_id && r.school_id == self.school.id)
        {
            return Err(unknown());
        }
        let old = e
            .state
            .bindings
            .iter()
            .find(|b| b.profile_id == c.profile_id);
        let row = Binding {
            id: old.map_or_else(|| self.repo.generate_id(), |v| v.id.clone()),
            school_id: self.school.id.clone(),
            staff_id: c.staff_id,
            academic_year_id: e.year.clone(),
            profile_id: c.profile_id,
            custom_scopes: c.custom_scopes,
            use_default_scopes: c.use_default_scopes,
            sort_order: old.map_or_else(
                || {
                    e.state
                        .bindings
                        .iter()
                        .map(|v| v.sort_order + 1)
                        .max()
                        .unwrap_or(0)
                },
                |v| v.sort_order,
            ),
            warnings: vec![],
            created_at: old.map_or(self.at, |v| v.created_at),
            updated_at: self.at,
        };
        e.state.bindings.retain(|b| b.id != row.id);
        e.state.bindings.push(row.clone());
        let report = self.finish(&mut e, &row.custom_scopes, None, c.preview_only)?;
        let saved = if c.preview_only {
            row
        } else {
            e.state
                .bindings
                .into_iter()
                .find(|b| b.id == row.id)
                .ok_or(Error::Storage)?
        };
        Ok((saved, report))
    }
    pub fn reorder(&self, c: Reorder) -> Result<(Vec<Binding>, Report)> {
        let mut e = self.edit(&c.staff_id, Some(&c.academic_year_id))?;
        e.state.reorder(&c.profile_ids, self.at)?;
        let report = self.finish(&mut e, &[], None, false)?;
        e.state.bindings.sort_by(|a, b| a.id.cmp(&b.id));
        Ok((e.state.bindings, report))
    }
    pub fn detach(&self, c: &Detach) -> Result<Report> {
        let mut e = self.edit(&c.staff_id, Some(&c.academic_year_id))?;
        e.state.bindings.retain(|b| b.profile_id != c.profile_id);
        if e.before.bindings.len() == e.state.bindings.len() {
            return Err(Error::Conflict(
                "UNKNOWN_PERMISSION_PROFILE_BINDING",
                "This staff member does not have that permission profile in this year".into(),
            ));
        }
        self.finish(&mut e, &[], None, false)
    }
    pub fn defaults(&self, c: Select) -> Result<(Defaults, Report)> {
        let mut e = self.edit(&c.staff_id, Some(&c.academic_year_id))?;
        let old = e.state.defaults.as_ref();
        let row = Defaults {
            id: old.map_or_else(|| self.repo.generate_id(), |v| v.id.clone()),
            school_id: self.school.id.clone(),
            staff_id: c.staff_id,
            academic_year_id: e.year.clone(),
            scopes: c.scopes,
            created_at: old.map_or(self.at, |v| v.created_at),
            updated_at: self.at,
        };
        e.state.defaults = Some(row.clone());
        let report = self.finish(&mut e, &row.scopes, None, c.preview_only)?;
        Ok((row, report))
    }
    pub fn assign(&self, c: Assign) -> Result<(Manual, Report)> {
        self.actor.require_staff(&c.school_id)?;
        let mut e = self.edit(&c.staff_id, Some(&c.academic_year_id))?;
        let preview = c.preview_only;
        if self.repo.resolved(None)?.iter().any(|g| g.id == c.id) {
            return Err(Error::Conflict(
                "PROFILE_BOUND_GRANT_LOCKED",
                "Generated grants cannot be edited directly".into(),
            ));
        }
        let old = self.repo.manuals(None)?.into_iter().find(|v| v.id == c.id);
        let row = c.manual(old.as_ref(), &self.rules, self.at)?;
        e.state.manuals.retain(|b| b.id != row.id);
        e.state.manuals.push(row.clone());
        let report = self.finish(&mut e, &row.custom_scopes, Some(&row.id), preview)?;
        Ok((
            if preview {
                row
            } else {
                e.state.manuals.pop().ok_or(Error::Storage)?
            },
            report,
        ))
    }
    pub fn revoke(&self, c: &Revoke) -> Result<Report> {
        let row = self
            .repo
            .manuals(None)?
            .into_iter()
            .find(|v| v.id == c.assignment_id)
            .ok_or_else(|| {
                Error::Conflict(
                    "UNKNOWN_PERMISSION_ASSIGNMENT",
                    "Unknown manual permission assignment".into(),
                )
            })?;
        let mut e = self.edit(&row.staff_id, Some(&row.academic_year_id))?;
        e.state.manuals.retain(|b| b.id != row.id);
        self.finish(&mut e, &[], None, false)
    }
}
pub fn profiles(repo: &impl Access, a: &Actor) -> Result<Vec<Role>> {
    a.access_control(false)?;
    repo.roles()
}
pub fn bindings(repo: &impl Access, a: &Actor) -> Result<Vec<Binding>> {
    a.access_control(false)?;
    repo.role_bindings(None)
}
pub fn defaults(repo: &impl Access, a: &Actor) -> Result<Vec<Defaults>> {
    a.access_control(false)?;
    repo.scope_defaults(None)
}
pub fn manual(repo: &impl Access, a: &Actor) -> Result<Vec<Manual>> {
    a.access_control(false)?;
    repo.manuals(None)
}
pub fn assignments(repo: &impl Access, a: &Actor) -> Result<Vec<Resolved>> {
    a.access_control(false)?;
    repo.resolved(None)
}
