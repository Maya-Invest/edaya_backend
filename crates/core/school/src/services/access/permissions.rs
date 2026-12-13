use super::*;

pub(super) struct Targets {
    pub(super) classes: Vec<Class>,
    grades: Vec<Grade>,
    subjects: Vec<Subject>,
    students: HashMap<StudentId, String>,
}
impl Targets {
    pub(super) fn load<'s>(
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
    pub(super) fn label(&self, scope: &Scope) -> Option<String> {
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
