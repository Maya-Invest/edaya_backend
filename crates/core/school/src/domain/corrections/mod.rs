//! Review and revision of attendance, incident, logbook and report records.

use crate::domain::{
    reporting::results,
    school_life::{attendance, incidents, logbook},
    *,
};

mod attendance_marks;
mod comments;
mod requests;

use attendance::{Mark, Record};
use requests::text;

pub use attendance_marks::{Checkpoint, EditMark, MarkEvent, MarkPayload, MarkResult, Search};
pub use comments::{FeedbackEvent, ReportField, ReportProposal};
pub use requests::{
    Action, AttendanceProposal, Correction, Decide, Proposal, Request, Revision, Snapshot,
};
