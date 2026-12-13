//! Placement, promotion and subject participation.
use crate::{
    domain::{
        enrollment::participation::{Manage, Offering, Outcome, Participation},
        *,
    },
    ports::{people::Catalog, timetable::Calendar},
};

pub trait Placements {
    fn class(&self, id: &ClassId) -> Result<Class>;
    fn student(&self, id: &StudentId) -> Result<Student>;
    fn enrollment(&self, id: &EnrollmentId) -> Result<Option<Enrollment>>;
    fn history(&self, student: &StudentId) -> Result<Vec<Enrollment>>;
    fn occupancy(&self, class: &ClassId) -> Result<u32>;
    fn insert(&self, enrollment: &Enrollment) -> Result<()>;
    fn update(&self, enrollment: &Enrollment) -> Result<()>;
}

pub trait Rosters {
    fn roster_class(&self, id: &ClassId) -> Result<Class>;
    fn active_students(&self, id: &ClassId) -> Result<Vec<Student>>;
}

pub trait Subjects: Catalog + Placements {
    fn offerings(&self, class: &ClassId) -> Result<Vec<Offering>>;
    fn selections(&self, enrollment: &EnrollmentId) -> Result<Vec<Participation>>;
    fn save_selection(&self, selection: &Participation) -> Result<()>;
    fn next_selection_id(&self) -> String;
}

pub trait Selections: Subjects + Calendar {
    fn selection_result(&self, p: &Profile, cmd: &Manage) -> Result<Option<Outcome>>;
    fn commit_selection(&self, p: &Profile, cmd: &Manage, outcome: &Outcome) -> Result<()>;
    fn erase_selection(&self, row: &Participation) -> Result<()>;
    fn offering_selections(&self, ids: &[OfferingId]) -> Result<Vec<(Enrollment, Participation)>>;
    fn selection_dependencies(&self, offering: &OfferingId, student: &StudentId) -> Result<bool>;
    fn draft_times(&self, offering: &OfferingId) -> Result<Vec<(String, Instant)>>;
    fn invalidate_draft(&self, id: &str) -> Result<()>;
}
