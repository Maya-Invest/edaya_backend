//! Bind a principal to live school membership and enforce access in each use case.
use crate::domain::academics::teaching;

use crate::domain::*;

mod access;
mod assessment_rules;
mod attachments;
mod attendance_rules;
pub mod conversation;
mod guardians;
pub mod imports;
mod school_life_access;
mod school_scope;
mod staff_access;

pub use guardians::bind_guardian;
pub use school_scope::StudentScope;
pub use staff_access::{bind_owner, current_staff, meets_assurance};

pub struct Actor {
    profile: Profile,
    year: Option<YearId>,
    teaching: Vec<teaching::AssignedSubject>,
}
impl Actor {
    /// Bind a verified principal to a single live school profile. Headers only select it.
    pub fn select(
        principal: &Principal,
        school: &SchoolId,
        mut profile: Profile,
        year: Option<YearId>,
        now: Instant,
    ) -> Result<Self> {
        if profile.school_id != *school || profile.subject_id != principal.subject {
            return Err(Error::Forbidden);
        }
        if let Some(scope) = &principal.teacher_scope
            && (profile.kind != Kind::Teacher
                || scope.teacher_id != profile.actor_id
                || scope.school_id != *school)
        {
            return Err(Error::Forbidden);
        }
        profile.grants.retain(|g| {
            !g.scopes.is_empty()
                && g.starts_at.is_none_or(|v| v <= now)
                && g.ends_at.is_none_or(|v| v > now)
                && g.academic_year_id
                    .as_ref()
                    .zip(year.as_ref())
                    .is_none_or(|(g, y)| g == y)
        });
        if profile.kind == Kind::Teacher {
            // A session cannot inherit authority from cached teacher grants.
            profile.grants.clear();
        }
        Ok(Self {
            profile,
            year,
            teaching: vec![],
        })
    }
    pub fn profile(&self) -> &Profile {
        &self.profile
    }
    pub fn year(&self) -> Option<&YearId> {
        self.year.as_ref()
    }

    fn scopes<'a>(
        &'a self,
        permission: &'a str,
        year: &'a YearId,
    ) -> impl Iterator<Item = &'a Scope> {
        self.profile
            .grants
            .iter()
            .filter(move |g| {
                g.permission == permission && g.academic_year_id.as_ref().is_none_or(|s| s == year)
            })
            .flat_map(|g| &g.scopes)
    }
    pub fn class_access(&self, permission: &str, class: &Class) -> bool {
        class.school_id == self.profile.school_id
            && self
                .scopes(permission, &class.academic_year_id)
                .any(|s| match s {
                    Scope::School => true,
                    Scope::GradeLevel { grade_level_id } => *grade_level_id == class.grade_level_id,
                    Scope::ClassGroup { class_group_id } => *class_group_id == class.id,
                    Scope::Subject {
                        grade_level_id,
                        class_group_id: Some(id),
                        ..
                    } if self.profile.kind == Kind::Teacher => {
                        *id == class.id && *grade_level_id == class.grade_level_id
                    }
                    Scope::All { grain } => matches!(grain.as_str(), "grade_level" | "class_group"),
                    _ => false,
                })
    }
    pub fn manage(
        &self,
        student: &Student,
        placement: Option<&Class>,
        destination: &Class,
    ) -> Result<()> {
        const MANAGE: &str = "ENROLLMENT_MANAGE";
        let student_access = self
            .scopes(MANAGE, &destination.academic_year_id)
            .any(|s| match s {
                Scope::School => true,
                Scope::All { grain } => grain == "student",
                Scope::Student { student_id } => *student_id == student.id,
                _ => false,
            })
            || placement.is_some_and(|old| self.class_access(MANAGE, old));
        if self.profile.kind != Kind::Staff
            || student.school_id != self.profile.school_id
            || !student_access
            || !self.class_access(MANAGE, destination)
            || placement.is_some_and(|old| !self.class_access(MANAGE, old))
        {
            return Err(Error::Forbidden);
        }
        Ok(())
    }

    pub fn roster(&self, class: &Class, teacher_year: Option<&YearId>) -> Result<()> {
        if self
            .year()
            .is_some_and(|year| *year != class.academic_year_id)
        {
            return Err(Error::Forbidden);
        }
        match (self.profile.kind, teacher_year) {
            (Kind::Staff, None)
                if self.class_access("ENROLLMENT_READ", class)
                    && self.class_access("STUDENT_READ", class) =>
            {
                Ok(())
            }
            (Kind::Teacher, Some(y))
                if self.year() == Some(y)
                    && y == &class.academic_year_id
                    && self.class_access("CLASS_READ", class)
                    && self.class_access("ENROLLMENT_READ", class)
                    && self.class_access("STUDENT_READ", class) =>
            {
                Ok(())
            }
            _ => Err(Error::Forbidden),
        }
    }
}
