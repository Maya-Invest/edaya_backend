use super::*;

impl Actor {
    pub fn catalog(&self, years: bool) -> Result<()> {
        if self.profile.kind == Kind::Teacher
            || self.profile.grants.iter().any(|grant| {
                grant.permission == "WORKSPACE_ACCESS"
                    || (years && grant.permission == "SCHOOL_LIFECYCLE_MANAGE")
            })
        {
            Ok(())
        } else {
            Err(Error::Forbidden)
        }
    }
}
impl Actor {
    pub fn require_staff(&self, school: &SchoolId) -> Result<()> {
        if self.profile.kind == Kind::Staff && self.profile.school_id == *school {
            Ok(())
        } else {
            Err(Error::Forbidden)
        }
    }
    pub fn school_grant(&self, permission: &str) -> bool {
        self.profile.grants.iter().any(|g| {
            g.permission == permission
                && g.academic_year_id
                    .as_ref()
                    .is_none_or(|y| Some(y) == self.year())
                && g.scopes.iter().any(|s| matches!(s, Scope::School))
        })
    }
    pub fn class_visible(&self, c: &Class) -> bool {
        matches!(self.profile.kind, Kind::Staff | Kind::Teacher)
            && [
                "CLASS_READ",
                "ACADEMIC_PROGRAM_READ",
                "ACADEMIC_PROGRAM_MANAGE",
                "GRADE_MANAGE",
                "ATTENDANCE_RECORD",
                "CLASS_LOGBOOK_MANAGE",
                "DISCIPLINE_CREATE",
                "GRADE_READ",
                "CLASS_LOGBOOK_READ",
                "ATTENDANCE_READ",
            ]
            .into_iter()
            .any(|p| self.class_access(p, c))
    }
}
#[derive(Default)]
pub struct StudentScope {
    pub all: bool,
    pub ids: Vec<StudentId>,
    pub classes: Vec<ClassId>,
}
impl Actor {
    pub fn school_for_year(&self, permission: &str, year: &YearId) -> bool {
        self.scopes(permission, year)
            .any(|scope| matches!(scope, Scope::School))
    }
    pub fn student_scope(
        &self,
        permission: &str,
        year: &YearId,
        classes: &[Class],
    ) -> StudentScope {
        let mut scope = StudentScope::default();
        for s in self.scopes(permission, year) {
            match s {
                Scope::School => scope.all = true,
                Scope::All { grain } if grain == "student" => scope.all = true,
                Scope::Student { student_id } => scope.ids.push(student_id.clone()),
                _ => {}
            }
        }
        if !scope.all {
            scope.classes = classes
                .iter()
                .filter(|c| c.academic_year_id == *year && self.class_access(permission, c))
                .map(|c| c.id.clone())
                .collect();
        }
        scope
    }
}

impl Actor {
    pub fn require_student_in_year(
        &self,
        permission: &str,
        student: &StudentId,
        year: &YearId,
        classes: &[Class],
        placements: &[Enrollment],
    ) -> Result<()> {
        self.require_staff(&self.profile.school_id)?;
        let scope = self.student_scope(permission, year, classes);
        if self.year().is_none_or(|selected| year == selected)
            && (scope.all
                || scope.ids.contains(student)
                || placements.iter().any(|row| {
                    row.active()
                        && row.student_id == *student
                        && row.academic_year_id == *year
                        && scope.classes.contains(&row.class_group_id)
                }))
        {
            Ok(())
        } else {
            Err(Error::Forbidden)
        }
    }
    pub fn auto_billing(&self, year: Option<&YearId>) -> bool {
        self.profile.kind==Kind::Staff&&self.school_grant("FINANCIAL_CATALOG_MANAGE")&&self.profile.grants.iter().any(|g|g.permission=="PAYMENT_RECORD"&&year.is_none_or(|y|g.academic_year_id.as_ref().is_none_or(|id|y==id))
            && g.scopes.iter().any(|s|matches!(s,Scope::School)||matches!(s,Scope::All{grain} if matches!(grain.as_str(),"student"|"class_group"|"grade_level"))))
    }
}
