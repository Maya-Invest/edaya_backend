//! Students, guardians, staff, registration and annual records.
use crate::domain::{academics::teaching, people::staff, school_life::attendance};
use crate::{
    domain::{
        academics::catalog::StaffMember,
        people::{
            RegisterGuardian, RegisterStudent,
            family::{Guardian, GuardianLink},
            intake::{Correct, Corrected, Group, Label, LabelKind, StudentAnnual, TeacherAnnual},
            staff::Assignment,
        },
        school_life::attendance::{Record, Sheet},
        *,
    },
    ports::{
        academics::TeachingReads,
        access::Profiles,
        documents::Files,
        enrollment::Placements,
        finance::Finance,
        read_models::{StaffCatalog, YearScopes},
    },
};

#[derive(Clone, Copy)]
pub enum Creation<'a> {
    Staff(&'a staff::Register),
    Teacher(&'a teaching::RegisterTeacher),
    Student(&'a RegisterStudent),
    Guardian(&'a RegisterGuardian),
}

pub trait IdGenerator {
    fn generate_id(&self) -> String;
}

pub trait Registry: IdGenerator + Families + Placements + crate::ports::onboarding::Local {
    fn replay_creation(&self, profile: &Profile, creation: Creation<'_>) -> Result<Option<String>>;
    fn finish_creation(
        &self,
        profile: &Profile,
        creation: Creation<'_>,
        id: &str,
        now: Instant,
    ) -> Result<()>;
    fn registered_student(&self, id: &StudentId) -> Result<Option<Student>>;
    fn registered_guardian(&self, id: &ActorId) -> Result<Option<Guardian>>;
    fn identifier_taken(&self, creation: Creation<'_>, identifier: &str) -> Result<bool>;
    fn insert_student(&self, row: &Student) -> Result<()>;
    fn update_student(&self, row: &Student) -> Result<()>;
    fn insert_guardian(&self, row: &Guardian) -> Result<()>;
    fn delete_guardian(&self, id: &ActorId) -> Result<()>;
    fn guardian_has_dependencies(&self, id: &ActorId) -> Result<bool>;
}

pub struct Page {
    pub limit: u32,
    pub offset: u32,
}

pub trait Catalog {
    fn school_info(&self) -> Result<School>;
    fn school_years(&self) -> Result<Vec<AcademicYear>>;
}

pub trait Families: Profiles + Catalog {
    fn relationship(&self, guardian: &ActorId, student: &StudentId)
    -> Result<Option<GuardianLink>>;
    fn priority_taken(&self, row: &GuardianLink) -> Result<bool>;
    fn store_link(&self, row: &GuardianLink) -> Result<()>;
    fn drop_link(&self, row: &GuardianLink) -> Result<()>;
    fn children(&self, guardian: &ActorId) -> Result<Vec<Student>>;
    fn placements(&self, guardian: &ActorId) -> Result<Vec<(Enrollment, String)>>;
    fn marks(
        &self,
        guardian: &ActorId,
        year: &YearId,
        student: &StudentId,
        page: Page,
    ) -> Result<Vec<Record>>;
    fn sheets(
        &self,
        guardian: &ActorId,
        year: &YearId,
        ids: &[SheetId],
        page: Page,
    ) -> Result<Vec<Sheet>>;
    fn save_guardian(&self, guardian: &Guardian) -> Result<()>;
}

pub trait StaffReads: StaffCatalog + TeachingReads {
    fn authored_notes(&self, id: &ActorId) -> Result<bool>;
    fn incident_dependency(&self, id: &ActorId) -> Result<bool>;
    fn manual_grants(&self, staff: &ActorId, year: &YearId) -> Result<Vec<Grant>>;
    fn members(&self) -> Result<Vec<StaffMember>>;
    fn responsibilities(
        &self,
        staff: Option<&ActorId>,
        year: Option<&YearId>,
    ) -> Result<Vec<Assignment>>;
    fn assignment_class(&self, id: &ClassId) -> Result<Class>;
    fn assignment_assessment(&self, id: &str) -> Result<assessments::Sheet>;
    fn assignment_lesson(&self, id: &LessonId) -> Result<attendance::Lesson>;
}

pub trait StaffWrites: Registry {
    fn store_member(&self, row: &StaffMember) -> Result<()>;
    fn delete_member(&self, id: &ActorId) -> Result<()>;
    fn staff_assignment(&self, id: &str) -> Result<Option<Assignment>>;
    fn save_responsibility(&self, row: &Assignment) -> Result<()>;
    fn delete_responsibility(&self, id: &str) -> Result<()>;
}

pub trait Intake: Finance + Files {
    fn labels(&self, kind: LabelKind, id: Option<&str>) -> Result<Vec<Label>>;
    fn save_label(&self, kind: LabelKind, v: &Label) -> Result<()>;
    fn label_in_use(&self, kind: LabelKind, v: &Label) -> Result<bool>;
    fn remove_label(&self, kind: LabelKind, id: &str) -> Result<()>;
    fn student_profiles(&self, scope: &YearScopes) -> Result<Vec<StudentAnnual>>;
    fn teacher_profiles(&self, years: &[YearId]) -> Result<Vec<TeacherAnnual>>;
    fn student_annual(&self, id: &StudentId, y: &YearId) -> Result<Option<StudentAnnual>>;
    fn teacher_annual(&self, id: &ActorId, y: &YearId) -> Result<Option<TeacherAnnual>>;
    fn profile_of_student(&self, id: &str) -> Result<Option<StudentAnnual>>;
    fn profile_of_teacher(&self, id: &str) -> Result<Option<TeacherAnnual>>;
    fn save_student_annual(&self, v: &StudentAnnual) -> Result<()>;
    fn save_teacher_annual(&self, v: &TeacherAnnual) -> Result<()>;
    fn remove_annual(&self, teacher: bool, id: &str) -> Result<()>;
    fn finance_exists(&self) -> Result<bool>;
    fn human_identifier(&self, q: &Correct) -> Result<Option<(Option<String>, bool)>>;
    fn taken(&self, group: Group, id: &str, value: &str) -> Result<bool>;
    fn previous_correction(&self, p: &Profile, q: &Correct) -> Result<Option<Corrected>>;
    fn commit_correction(
        &self,
        p: &Profile,
        q: &Correct,
        record: &Corrected,
        at: Instant,
    ) -> Result<()>;
}
