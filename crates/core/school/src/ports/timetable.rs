//! Lessons, scheduling and resource allocation.
use crate::domain::school_life::attendance;
use crate::{
    domain::{
        assessments::Sheet,
        read_models::home::Event,
        timetable::{
            calendar::{Dates, LessonSession, Summary},
            scheduling::{Absence, Allocation, Resource, Schedule},
        },
        *,
    },
    ports::{
        academics::Curriculum,
        people::Families,
        read_models::Home,
        school_life::{Attendance, SchoolLife},
    },
};

pub trait Scheduling: Curriculum + SchoolLife {
    fn lessons_between(&self, start: Instant, end: Instant) -> Result<Vec<LessonSession>>;
    fn assessments_between(&self, start: Instant, end: Instant) -> Result<Vec<Sheet>>;
    fn protected_sessions(&self, ids: &[LessonId]) -> Result<Vec<LessonId>>;
    fn discard_generated(&self, ids: &[LessonId]) -> Result<()>;
    fn insert_generated(&self, rows: &[&LessonSession]) -> Result<()>;
    fn schedules(&self) -> Result<Vec<Schedule>>;
    fn schedule(&self, id: &str) -> Result<Option<Schedule>>;
    fn save_schedule(&self, v: &Schedule) -> Result<()>;
    fn drop_schedule(&self, id: &str) -> Result<()>;

    fn resources(&self) -> Result<Vec<Resource>>;
    fn resource(&self, id: &str) -> Result<Option<Resource>>;
    fn save_resource(&self, v: &Resource) -> Result<()>;
    fn drop_resource(&self, id: &str) -> Result<()>;

    fn allocations(&self) -> Result<Vec<Allocation>>;
    fn resource_assignment(&self, id: &str) -> Result<Option<Allocation>>;
    fn save_resource_assignment(&self, v: &Allocation) -> Result<()>;
    fn drop_resource_assignment(&self, id: &str) -> Result<()>;

    fn absences(&self) -> Result<Vec<Absence>>;
    fn absence(&self, id: &str) -> Result<Option<Absence>>;
    fn save_absence(&self, v: &Absence) -> Result<()>;
    fn drop_absence(&self, id: &str) -> Result<()>;
    fn scheduled_lesson(&self, id: &LessonId) -> Result<Option<LessonSession>>;
    fn insert_session(&self, row: &LessonSession) -> Result<()>;
}

pub struct LessonScope {
    pub classes: Vec<ClassId>,
    pub subjects: Vec<OfferingId>,
    pub lessons: Vec<LessonId>,
}

pub struct StudentMark {
    pub id: String,
    pub date: Instant,
    pub lesson: Option<LessonId>,
    pub summary: Summary,
}

pub trait Calendar: Families + Home + Attendance {
    fn sessions(
        &self,
        scope: &LessonScope,
        range: Option<(Instant, Instant)>,
    ) -> Result<Vec<LessonSession>>;
    fn family_lessons(&self, guardian: &ActorId, year: &YearId) -> Result<Vec<LessonSession>>;
    fn assessments_in(&self, scope: &LessonScope, range: (Instant, Instant)) -> Result<Vec<Event>>;
    fn lesson_states(&self, ids: &[LessonId]) -> Result<Vec<(LessonId, bool, bool)>>;
    fn student_marks(
        &self,
        student: &StudentId,
        year: &YearId,
        dates: Dates,
        lessons: &[LessonId],
    ) -> Result<Vec<StudentMark>>;
    fn conflict(&self, row: &LessonSession) -> Result<bool>;
    fn save_session(&self, row: &LessonSession, sheet: Option<&attendance::Sheet>) -> Result<()>;
}
