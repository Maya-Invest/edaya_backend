//! Academic years, curriculum and teaching assignments.
use crate::{
    domain::{
        academics::{
            academic::Resource,
            catalog::{Grade, Period, PeriodDefinition},
            curriculum::Category,
            teaching::{AssignedSubject, Assignment, ClassSubject, Program, Subject, Teacher},
        },
        enrollment::participation::Participation,
        *,
    },
    ports::{
        assessments::Grading,
        enrollment::{Selections, Subjects},
        people::Intake,
        read_models::StaffCatalog,
        school_life::Logbook,
    },
};

pub trait CalendarWrites: StaffCatalog + Subjects {
    fn write_year(&self, year: &AcademicYear) -> Result<()>;
    fn write_period(&self, period: &Period) -> Result<()>;
    fn write_definition(&self, row: &PeriodDefinition) -> Result<()>;
    fn dependent(&self, resource: Resource, id: &str) -> Result<bool>;
    fn remove_entry(&self, resource: Resource, id: &str) -> Result<()>;
    fn enrollments_in(
        &self,
        year: &YearId,
        period: Option<&str>,
    ) -> Result<Vec<(Enrollment, Participation)>>;
}

pub trait Curriculum: Grading + Intake + Logbook + Selections {
    fn categories(&self) -> Result<Vec<Category>>;
    fn save_category(&self, v: &Category) -> Result<()>;
    fn remove_category(&self, id: &str) -> Result<()>;
    fn category_has_subjects(&self, id: &str) -> Result<bool>;
    fn save_level(&self, v: &Grade) -> Result<()>;
    fn level_in_use(&self, g: &GradeId) -> Result<bool>;
    fn delete_level(&self, g: &GradeId) -> Result<()>;
    fn write_class(&self, v: &Class) -> Result<()>;
    fn class_in_use(&self, id: &ClassId) -> Result<bool>;
    fn delete_class(&self, id: &ClassId) -> Result<()>;
    fn class_placements(&self, id: &ClassId) -> Result<Vec<Enrollment>>;
    fn subject_row(&self, id: &AcademicSubjectId) -> Result<Option<Subject>>;
    fn delete_subject(&self, id: &AcademicSubjectId) -> Result<()>;
    fn subject_offerings(&self, id: &AcademicSubjectId) -> Result<Vec<ClassSubject>>;
    fn offering_row(&self, id: &OfferingId) -> Result<Option<ClassSubject>>;
    fn offering_in_use(&self, id: &OfferingId) -> Result<bool>;
    fn insert_offering(&self, v: &ClassSubject) -> Result<()>;
    fn delete_offering(&self, id: &OfferingId) -> Result<()>;
    fn future_assessments(&self, id: &OfferingId, at: Instant) -> Result<bool>;
    fn protected_lesson(&self, id: &LessonId) -> Result<bool>;
}

pub trait TeachingReads {
    fn teachers(&self, id: Option<&ActorId>) -> Result<Vec<Teacher>>;
    fn assignments(
        &self,
        teacher: Option<&ActorId>,
        year: Option<&YearId>,
    ) -> Result<Vec<Assignment>>;
    fn program(&self, year: Option<&YearId>) -> Result<Program>;
    fn teacher_offerings(&self, ids: &[OfferingId]) -> Result<Vec<AssignedSubject>>;
}

pub trait TeachingWrites: crate::ports::people::Registry {
    fn insert_teacher(&self, teacher: &Teacher) -> Result<()>;
    fn update_teacher(&self, teacher: &Teacher) -> Result<()>;
    fn teacher_profile_dependency(&self, id: &ActorId) -> Result<bool>;
    fn delete_teacher(&self, id: &ActorId) -> Result<()>;
    fn assignment(&self, id: &str) -> Result<Option<Assignment>>;
    fn save_assignment(&self, row: &Assignment) -> Result<()>;
    fn delete_assignment(&self, id: &str) -> Result<()>;
}
