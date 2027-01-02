use crate::domain::academics::{catalog, teaching};
use crate::domain::*;
use assessments::{Calculation, Mark, Sheet};
use assessments::{conflict, required};
use catalog::GradingPolicy;
use onboarding::curriculum::ReportModule;
use std::collections::{BTreeMap, HashMap, HashSet};
use teaching::Subject;

type Weights = BTreeMap<String, f64>;

mod calculations;
mod cohort;
mod family;
mod history;
mod invalidation;
mod ranking;
mod reports;
mod sections;

pub(crate) use calculations::{AssessmentInputs, PeriodSheets};
pub use calculations::{EvaluationSet, Sources};
pub use cohort::{Aggregation, Page, SourceReport, rank_cohort};
pub use family::{MarkPage, PeriodResults};
pub use history::{
    History, HistoryItem, OccurrenceQuery, SourceMark, SourceSheet, SubjectQuery, SubjectTotals,
};
pub use invalidation::{DraftCandidate, DraftUpdate, ReportChange};
pub(crate) use ranking::annual_rank;
pub use reports::{
    Attendance, Comments, Generate, Publish, Report, RosterQuery, SectionComment, stale,
};
pub use sections::{Contribution, Section};
