use crate::domain::access::authorization::Actor;
use crate::domain::reporting::results;
use crate::domain::{
    academics::{
        catalog::{AcademicYear, Grade, GradeScale, ProgressCursor, ReportSetting},
        teaching::Subject,
    },
    assessments::{Calculation, Entry, conflict, grading::*, required},
    onboarding::curriculum::ReportModule,
    *,
};
use crate::ports::assessments::{Edit, Grading};
use std::collections::{HashMap, HashSet};

const CONFIG: &str = "REPORT_CARD_CONFIGURE";
const SCALE: &str = "GRADE_SCALE_CONFIGURE";
const VIEW: &[&str] = &[
    "ACADEMIC_CATALOG_READ",
    "ACADEMIC_CATALOG_MANAGE",
    CONFIG,
    "ACADEMIC_PROGRAM_READ",
    "ACADEMIC_PROGRAM_MANAGE",
    "REPORT_CARD_GENERATE",
];

mod configuration;
mod progress;
mod scales;

pub use configuration::{Configuration, configure, read};
pub use progress::advance;
use scales::scope;
pub use scales::{policy, report_modules, scale, scales};
