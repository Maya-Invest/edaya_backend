//! Workload, period grids and placement constraints shared by class and school generation.
use crate::domain::{
    academics::{
        catalog::PeriodDefinition,
        teaching::{Assignment, AssignmentStatus, Program, Teaching},
    },
    school_life::CalendarEntry,
    timetable::{
        calendar::{Dates, LessonSession, Status},
        scheduling::{self, Absence},
    },
    *,
};
use chrono::{Datelike, Duration, NaiveDate};
use std::collections::{BTreeMap, HashMap, HashSet};

// Keep serialized planning inputs deterministic for concurrent edit checks.
type Overrides = BTreeMap<String, u32>;

mod demand;
mod grid;
mod occupancy;
mod plan;
mod settings;
mod solver;

use demand::Demand;
pub use demand::Input;
use grid::monday;
pub use grid::{Cell, Grid, unknown, validate};
use occupancy::{Busy, Occupancy};
pub use plan::{Placement, Planned, Timetable, Unmet};
pub use settings::{Generate, Options, Parameters, Settings};
use solver::solve;
