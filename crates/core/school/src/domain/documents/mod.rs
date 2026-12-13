//! Document issuance, attachments and photos.

use crate::domain::{documents::files::Attachment, reporting::results, *};
use std::collections::BTreeMap;

mod facts;
pub mod files;
mod issuance;
mod logbook;
mod reports;
mod templates;

pub use facts::{Facts, IncidentFacts, LedgerFacts, LedgerLine, SessionLine};
pub use issuance::{Assets, Packet, Projection, Selection, Work, iso, number};
pub use logbook::{
    BookChapter, BookCounts, BookEntry, BookPayload, BookSubject, LogbookFacts, family_note,
};
pub use reports::{Annual, Contributor, ReportFacts, Signer, SourcePeriod, TranscriptLine};
pub use templates::{Catalog, Fields, Issue, Label, Manage, Query, Template, Titles};

#[cfg(test)]
mod tests;
