use super::*;
use crate::domain::{academics::teaching, reporting::results};

impl Actor {
    pub fn assessment_access(
        &self,
        key: &str,
        class: &Class,
        offering: &teaching::ClassSubject,
        sheet: Option<&assessments::Sheet>,
    ) -> bool {
        if self.year().is_some_and(|y| *y != class.academic_year_id)
            || self.profile.school_id != class.school_id
            || offering.class_group_id != class.id
        {
            return false;
        }
        if self.profile.kind == Kind::Teacher
            && matches!(key, "ASSESSMENT_READ" | "GRADE_READ" | "TIMETABLE_READ")
        {
            return self.class_access(key, class);
        }
        self.offering_access(
            key,
            class,
            offering,
            sheet.and_then(|s| s.lesson_session_id.as_ref()),
        ) || (self.profile.kind == Kind::Staff
            && self
                .scopes(key, &class.academic_year_id)
                .any(|scope| match scope {
                    Scope::Assessment {
                        assessment_id,
                        class_group_id,
                        class_subject_id,
                    } => sheet.is_some_and(|s| {
                        s.id == *assessment_id
                            && *class_group_id == class.id
                            && *class_subject_id == offering.id
                    }),
                    Scope::All { grain } => grain == "assessment",
                    _ => false,
                }))
    }
    pub fn offering_access(
        &self,
        key: &str,
        class: &Class,
        offering: &teaching::ClassSubject,
        lesson: Option<&LessonId>,
    ) -> bool {
        if class.school_id != self.profile.school_id
            || class.id != offering.class_group_id
            || self
                .year()
                .is_some_and(|year| year != &class.academic_year_id)
        {
            return false;
        }
        match self.profile.kind {
            Kind::Teacher => {
                matches!(
                    key,
                    "CLASS_LOGBOOK_MANAGE"
                        | "CLASS_LOGBOOK_READ"
                        | "ASSESSMENT_MANAGE"
                        | "GRADE_MANAGE"
                        | "REPORT_CARD_COMMENT"
                ) && self.teaching.iter().any(|s| {
                    s.offering == offering.id
                        && s.class == class.id
                        && s.year == class.academic_year_id
                        && s.subject == offering.subject_id
                })
            }
            Kind::Staff => {
                self.class_access(key, class)
                    || self.scopes(key, &class.academic_year_id).any(|s| match s {
                        Scope::LessonSession {
                            lesson_session_id,
                            class_group_id,
                            class_subject_id,
                        } => {
                            lesson == Some(lesson_session_id)
                                && *class_group_id == class.id
                                && *class_subject_id == offering.id
                        }
                        Scope::Subject {
                            grade_level_id,
                            class_group_id,
                            subject_id,
                        } => {
                            *grade_level_id == class.grade_level_id
                                && class_group_id.as_ref().is_none_or(|id| *id == class.id)
                                && subject_id
                                    .as_ref()
                                    .is_none_or(|id| id == offering.subject_id.as_str())
                        }
                        Scope::All { grain } => grain == "subject",
                        _ => false,
                    })
            }
            _ => false,
        }
    }
}
impl Actor {
    pub fn grade_access(&self, permission: &str, grade: &GradeId, year: &YearId) -> bool {
        self.year().is_none_or(|y| y == year)
            && self.scopes(permission, year).any(|scope| match scope {
                Scope::School => true,
                Scope::GradeLevel { grade_level_id } => grade_level_id == grade,
                Scope::All { grain } => grain == "grade_level",
                _ => false,
            })
    }
}
impl Actor {
    pub fn report_access(&self, permission: &str, class: &Class, student: &StudentId) -> bool {
        if class.school_id != self.profile.school_id
            || self.year().is_some_and(|y| *y != class.academic_year_id)
        {
            return false;
        }
        self.class_access(permission, class)
            || self
                .scopes(permission, &class.academic_year_id)
                .any(|s| match s {
                    Scope::Student { student_id } => student == student_id,
                    Scope::All { grain } => grain == "student",
                    _ => false,
                })
    }
    pub fn report_comment(
        &self,
        class: &Class,
        student: &StudentId,
        section: Option<&results::Section>,
    ) -> bool {
        const KEY: &str = "REPORT_CARD_COMMENT";
        match self.profile.kind {
            Kind::Staff => self.report_access(KEY, class, student),
            Kind::Teacher if self.report_access(KEY, class, student) => match section {
                Some(s) if s.section_kind == "subject" => self.teaching.iter().any(|target| {
                    target.class == class.id
                        && target.year == class.academic_year_id
                        && s.class_subject_id.as_ref() == Some(&target.offering)
                        && s.subject_id.as_ref() == Some(&target.subject)
                }),
                _ => self.scopes(KEY, &class.academic_year_id).any(
                    |s| matches!(s,Scope::ClassGroup{class_group_id} if *class_group_id==class.id),
                ),
            },
            _ => false,
        }
    }
}
