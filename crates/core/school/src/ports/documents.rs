//! Document issuance, attachments and photos.
use crate::domain::reporting::results;
use crate::{
    domain::{
        documents::{
            Catalog, Issue, Manage, Packet, Projection, Query, Template,
            files::{Attachment, Clear, Decision, Intent, Photo, Submission},
        },
        *,
    },
    ports::academics::TeachingWrites,
};

pub trait Documents:
    Files + crate::ports::reporting::Reports + crate::ports::finance::Finance
{
    fn has_render_lease(&self) -> Result<bool>;
    fn feedback_status(&self, id: &str, state: &str) -> Result<bool>;
    fn document_labels(&self) -> &'static Catalog;
    fn document_version(&self, data: &serde_json::Value) -> Result<String>;
    fn transcript_results(
        &self,
        student: &StudentId,
        year: &YearId,
    ) -> Result<Vec<results::Report>>;
    fn templates(&self) -> Result<&'static [Template]>;
    fn packet(&self, id: &str) -> Result<Option<Packet>>;
    /// Matching history in issuance order. The service checks each document's permissions.
    fn projections(&self, query: &Query) -> Result<Vec<Projection>>;
    fn projection(&self, id: &str) -> Result<Option<Projection>>;
    fn projections_by_id(&self, ids: &[String]) -> Result<Vec<Projection>>;
    fn latest_ready(&self, template: &str, source: &str) -> Result<Option<Projection>>;
    /// Ready family papers only, in ascending ID order after the supplied cursor.
    fn family_papers(
        &self,
        student: &StudentId,
        year: &YearId,
        after: &str,
        limit: usize,
    ) -> Result<Vec<Projection>>;
    fn next_number(&self, kind: &str, year: &YearId) -> Result<u64>;
    fn write_packet(&self, row: &Packet) -> Result<()>;
    fn prior_issuance(&self, p: &Profile, c: Action<'_>) -> Result<Option<String>>;
    fn journal(&self, p: &Profile, c: Action<'_>, id: &str, now: Instant) -> Result<()>;
    fn next_job(&self, now: Instant) -> Result<Option<Packet>>;
    fn bind_document(&self, file: &Attachment) -> Result<()>;
}

#[derive(Clone, Copy)]
pub enum Action<'a> {
    Request(&'a Issue),
    Correct(&'a Issue),
    Retry(&'a Manage),
    Void(&'a Manage),
}

#[derive(Clone, Copy)]
pub enum Change<'a> {
    Clear(&'a Clear),
    Submit(&'a Photo),
    Publish(&'a Photo),
    Review(&'a Decision),
    Withdraw(&'a Decision),
}

pub trait Files: TeachingWrites {
    fn intent(&self, id: &str) -> Result<Option<Intent>>;
    fn start_upload(&self, p: &Profile, upload: &Intent) -> Result<()>;
    fn accept_upload(&self, p: &Profile, file: &Attachment, now: Instant) -> Result<()>;
    fn detached(&self, id: &str) -> Result<bool>;
    fn detach(&self, id: &str, now: Instant) -> Result<()>;
    fn reserve_object(&self, key: &str, after: Instant) -> Result<()>;
    fn retire_object(&self, id: &str, at: Instant) -> Result<()>;
    fn next_disposal(&self) -> Result<Option<(String, Instant)>>;
    fn disposed(&self, key: &str) -> Result<()>;
    fn asset_school(&self, school: &School) -> Result<()>;
    fn attachment(&self, id: &str) -> Result<Option<Attachment>>;
    fn attachments(&self, ids: &[String]) -> Result<Vec<Attachment>>;
    fn submission(&self, id: &str) -> Result<Option<Submission>>;
    fn photos(&self, student: Option<&StudentId>) -> Result<Vec<Submission>>;
    fn pending_photo(&self, student: &StudentId) -> Result<Option<Submission>>;
    fn latest_review(&self, student: &StudentId) -> Result<Option<Submission>>;
    fn photo_for_attachment(
        &self,
        student: &StudentId,
        attachment: &str,
    ) -> Result<Option<Submission>>;
    fn save_photo(&self, row: &Submission) -> Result<()>;
    fn previous_change(&self, p: &Profile, cmd: Change<'_>) -> Result<Option<String>>;
    fn finish_change(&self, p: &Profile, cmd: Change<'_>, id: &str, now: Instant) -> Result<()>;
}
