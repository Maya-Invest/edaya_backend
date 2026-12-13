//! Document issuance, attachments and photos.

use crate::{
    domain::{
        access::authorization::Actor,
        documents::{
            files::{Attachment, conflict},
            *,
        },
        school_life::incidents,
        timetable::calendar,
        *,
    },
    ports::{
        documents::{Action, Documents},
        timetable::LessonScope,
    },
    services::Session,
};

mod access;
mod annual;
mod assets;
mod bulletins;
mod diary;
pub mod files;
mod issuance;
mod ledger;
mod queries;
mod sources;

use access::{can_void, changed, missing, permitted, template, unpublished};
use assets::{assets, school_year, student_name};
use sources::source;

pub use assets::Source;
pub(crate) use bulletins::queue_report;
pub(crate) use issuance::restart;
pub use issuance::{claim, finish, issue, manage};
pub use queries::{PAPER_PAGE_SIZE, bundle, catalog, download, file, get, list, papers};
