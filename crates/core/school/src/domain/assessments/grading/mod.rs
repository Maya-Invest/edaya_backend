use crate::domain::academics::{academic, catalog};
use crate::domain::*;
use assessments::{conflict, required};
use catalog::{Grade, GradeScale, GradingPolicy, ProgressCursor, ReportSetting, ScoreRange};
use onboarding::curriculum::ReportModule;
use std::collections::HashSet;

fn nullable<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Option<T>>, D::Error> {
    Option::deserialize(d).map(Some)
}

mod policy;
mod scales;

pub use policy::{Assignment, ModuleEdit, PolicyEdit, Reorder, ReportEdit, ScopeKey};
pub use scales::{Interval, Metadata, ModuleAction, ScaleAction, ScaleEdit};
