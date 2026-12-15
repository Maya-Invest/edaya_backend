//! Assessment sheets, marks, validation and grading policy.

use crate::{
    domain::{
        academics::{
            catalog::GradingPolicy,
            teaching::{ClassSubject, Program},
        },
        access::authorization::Actor,
        assessments::*,
        timetable::calendar,
        *,
    },
    ports::assessments::{Assessments, Command},
};
use std::collections::{BTreeMap, HashSet};

mod change_requests;
mod commands;
mod context;
pub mod grading;
mod queries;
mod review_queue;

use context::{
    Context, EDIT, READ, VALIDATE, VISIBLE, WRITE, date, load, roster, roster_with_marks, save,
    unlocked,
};

pub use change_requests::{decide, request};
pub use commands::{complete, create, record, remove, single, submit, update};
pub(crate) use context::{accessible, moved};
pub use queries::{
    Editor, Evaluations, FamilyMark, Standing, Summary, child_result, editor, evaluations, marks,
    period_marks, sheets, summary,
};
pub(crate) use review_queue::permissions as correction_permissions;
pub use review_queue::{Permissions, Queue, ReviewPage, queue, review};
