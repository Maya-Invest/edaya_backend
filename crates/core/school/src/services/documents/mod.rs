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
mod batch;
pub use batch::{Batch, BatchItem, Issued, issue_batch};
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

/// Bind a signed transfer to the currently authorized storage key.
pub enum Transfer {
    Read,
    Upload,
}
pub fn transfer(
    repo: &impl Documents,
    session: &Session,
    id: &str,
    key: Option<&str>,
    action: Transfer,
    now: Instant,
) -> Result<Attachment> {
    let file = match action {
        Transfer::Read => file(repo, session, id)?,
        Transfer::Upload => files::pending(repo, session, id, now)?,
    };
    if key != Some(file.storage_key.as_str()) {
        return Err(Error::Forbidden);
    }
    Ok(file)
}
