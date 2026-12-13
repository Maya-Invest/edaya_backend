//! Feedback is confidential. Each eligible student has one shared slot per target.
//! Results count distinct linked guardian accounts independently for each question.

use crate::domain::*;
use std::collections::{BTreeMap, HashSet};

mod aggregation;
mod campaigns;
mod responses;
mod validation;

use validation::{Moment, nullable};

pub use aggregation::{
    Aggregate, Count, Filter, Outcome, Preview, Round, Snapshot, Tally, Warning, aggregate,
};
pub use campaigns::{Answer, Campaign, FormEdit, Frozen, Question, RoundEdit, State, Template};
pub use responses::{Comment, Receipt, Response, Slot, Submission, Target, Theme};
pub use validation::{
    ANSWER, Answers, CLASS, CLOSED, Counts, DISABLED, INELIGIBLE, INVALID, MISSING, NO_SLOTS,
    NO_TARGETS, PURGED, TEMPLATE, clean, fail,
};

#[cfg(test)]
mod tests;
