//! Lessons, scheduling and resource allocation.
use crate::domain::school_life::attendance;
use crate::{
    domain::{
        academics::{
            catalog::PeriodDefinition,
            teaching::{Assignment, Program, Teacher},
        },
        assessments::Sheet,
        read_models::home::Event,
        school_life::CalendarEntry,
        timetable::{
            calendar::{Dates, LessonSession, Summary},
            scheduling::{Absence, Allocation, Resource, Schedule},
        },
        *,
    },
    ports::{
        academics::Curriculum,
        people::{Catalog, Families},
        read_models::Home,
        school_life::{Attendance, SchoolLife},
    },
};

pub struct TeachingResources {
    pub program: Program,
    pub assignments: Vec<Assignment>,
    pub teachers: Vec<Teacher>,
    pub absences: Vec<Absence>,
}

/// Generation reads the selected year's program, but teacher conflicts can
/// come from any overlapping academic year.
pub trait GenerationInputs: Catalog {
    fn planning_classes(&self) -> Result<Vec<Class>>;
    fn planning_calendar(
        &self,
        year: &YearId,
    ) -> Result<(Vec<PeriodDefinition>, Vec<CalendarEntry>)>;
    fn teaching_resources(&self, year: &YearId) -> Result<TeachingResources>;
    fn lessons_between(&self, start: Instant, end: Instant) -> Result<Vec<LessonSession>>;
    fn assessments_between(&self, start: Instant, end: Instant) -> Result<Vec<Sheet>>;
    fn protected_sessions(&self, ids: &[LessonId]) -> Result<Vec<LessonId>>;
}

/// Replace only the validated plan's eligible lessons in the caller's transaction.
pub trait LessonReplacement {
    fn replace_generated(&self, ids: &[LessonId], rows: &[&LessonSession]) -> Result<()>;
}

pub trait Scheduling: Curriculum + SchoolLife {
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
    /// Lessons of a weekly schedule that have not started or been cancelled.
    fn upcoming_lessons(&self, schedule: &Schedule, now: Instant) -> Result<Vec<LessonSession>>;
    fn drop_lessons(&self, ids: &[LessonId]) -> Result<()>;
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
