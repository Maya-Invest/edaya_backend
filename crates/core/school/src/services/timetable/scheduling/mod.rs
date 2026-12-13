use crate::domain::access::authorization::Actor;
use crate::domain::{academics::teaching, read_models::home, timetable::planning};
use crate::domain::{
    assessments::{Category, Sheet},
    timetable::{
        calendar::{Dates, LessonSession, Status},
        scheduling::*,
    },
    *,
};
use crate::ports::timetable::Scheduling;
use crate::services::{
    Session,
    academics::curriculum,
    timetable::calendar::{self, For},
};

fn school(a: &Actor, p: &[&str]) -> Result<()> {
    a.require_staff(&a.profile().school_id)?;
    if p.iter().any(|s| a.school_grant(s)) {
        Ok(())
    } else {
        Err(Error::Forbidden)
    }
}

mod generation;
mod resources;
mod schedules;

pub use generation::{Generation, Workspace, generate, prepare_generation, space, workspace};
pub use resources::{
    absence, absences, allocate, allocations, delete_absence, delete_allocation, delete_resource,
    resource, resources,
};
pub use schedules::{delete_schedule, materialize, save, schedules};
