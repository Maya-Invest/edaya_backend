//! Review and revision of attendance, incident, logbook and report records.

use crate::{
    domain::{
        access::authorization::Actor,
        corrections::*,
        reporting::results,
        school_life::{
            attendance::{Mark, Record, Sheet},
            logbook,
        },
        *,
    },
    ports::{
        corrections::{Command, Corrections, MarkCommand},
        timetable::LessonScope,
    },
    services::school_life::logbook as books,
};
use std::collections::BTreeMap;

mod attendance_marks;
mod commands;
mod grades;
mod mark_source;
mod queries;
mod sources;

use sources::{Source, can_publish, can_read, load, pending, unchanged};

pub use attendance_marks::{
    ReviewedCall, ReviewedRecord, checkpoint, correct, lesson_records, personal_request,
    review_call,
};
pub use commands::{decide, submit};
pub use grades::{GradeDetail, GradeRequest, QueueRequest, grade_detail};
pub use mark_source::MarkSource;
pub use queries::{
    Context, Detail, Eligibility, Events, Queue, Receipt, detail, eligibility, list,
};
pub(crate) use sources::can_review;

pub enum Review {
    Grade(Box<GradeDetail>),
    Teacher(Box<Detail>),
}
pub fn review(
    repo: &impl crate::ports::documents::Documents,
    actor: &Actor,
    id: &str,
) -> Result<Review> {
    if let Some(d) = grade_detail(repo, actor, id)? {
        Ok(Review::Grade(Box::new(d)))
    } else {
        Ok(Review::Teacher(Box::new(detail(repo, actor, id)?)))
    }
}
