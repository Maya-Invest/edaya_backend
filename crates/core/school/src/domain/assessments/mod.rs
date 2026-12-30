//! Assessment sheets, marks, validation and grading policy.

use crate::domain::{academics::catalog, *};
use std::collections::{BTreeMap, HashSet};

mod calculation;
pub mod grading;
mod marks;
#[cfg(feature = "query-cost")]
pub mod profile;
mod revisions;
mod sheets;
mod validation;

use catalog::{GradeScale, GradingPolicy};
use validation::{nullable, one};

pub(crate) use calculation::MarksBySheet;
pub use calculation::{average, competition, rankings, round};
pub use marks::{Batch, Calculation, Entry, Input, Mark, Mention, Single, Submit};
pub use revisions::{
    Action, Change, Correction, Decide, NewValue, Proposal, Request, Revision, Values,
};
pub use sheets::{
    Attachment, Category, Complete, Compliance, Create, Designation, Review, Sheet, Stage,
    Submission, Update,
};
pub use validation::{check_policy, conflict, required};

#[cfg(test)]
mod tests;
