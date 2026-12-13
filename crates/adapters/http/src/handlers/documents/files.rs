mod entities;
mod photos;
mod transfers;
mod uploads;

pub use super::validation::{data_uri, validate};
pub use crate::security::signed_links::{Links, PREFIX};
use crate::{request::body, response::render};
use edaya_school::domain::documents::files::{Attachment, Intent};
use edaya_school::domain::{Error, Instant, Result};
use edaya_school::{
    ports::documents::Documents,
    services::{Session, documents::files as app},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Serialize, Deserialize)]
pub enum Effect {
    Upload(Intent),
    Download(Attachment),
    Portraits(Vec<Attachment>),
    Papers(Vec<Attachment>, bool),
    Copy(Attachment),
    Bytes(Attachment),
    Done(Value),
}

pub fn external(method: &str, path: &str) -> bool {
    transfers::parse(method, path).is_some()
}

pub(crate) enum Action<'a> {
    External(transfers::Transfer<'a>),
    Attachments(&'a str, &'a str),
    Submissions(&'a str, &'a str),
    ClearSignature,
    ClearAsset,
    Photo(photos::Action),
}

pub(super) fn route<'a>(method: &'a str, path: &'a str) -> Option<Action<'a>> {
    use Action::*;
    use photos::Action::*;
    if let Some(transfer) = transfers::parse(method, path) {
        return Some(External(transfer));
    }
    if let Some(action) = path.strip_prefix("/core/entities/attachments/") {
        return Some(Attachments(method, action));
    }
    if let Some(action) = path.strip_prefix("/core/entities/student-photo-submissions/") {
        return Some(Submissions(method, action));
    }
    Some(match (method, path) {
        ("GET", "/core/guardian/child/photo") => Photo(ChildPhoto),
        ("POST", "/core/commands/clear-teacher-signature") => ClearSignature,
        ("POST", "/core/commands/clear-school-issuance-asset") => ClearAsset,
        ("POST", "/core/commands/submit-student-photo") => Photo(Submit),
        ("POST", "/core/commands/withdraw-student-photo-submission") => Photo(Withdraw),
        ("POST", "/core/commands/review-student-photo") => Photo(Review),
        ("POST", "/core/commands/publish-student-photo") => Photo(Publish),
        _ => return None,
    })
}

impl Action<'_> {
    pub(super) fn handle(
        self,
        repo: &impl Documents,
        s: &Session,
        input: Value,
        max: u32,
        now: Instant,
    ) -> Result<Value> {
        match self {
            Self::External(t) => render(t.handle(repo, s, input, max, now)?),
            Self::Attachments(method, key) => entities::attachments(repo, s, method, key, input),
            Self::Submissions(method, key) => entities::photos(repo, s, method, key, input),
            Self::ClearSignature => render(app::clear_signature(repo, s, body(input)?, now)?),
            Self::ClearAsset => render(app::clear_asset(repo, s, string(&input, "purpose")?, now)?),
            Self::Photo(action) => action.handle(repo, s, input, max, now),
        }
    }
}

fn string<'a>(data: &'a Value, key: &str) -> Result<&'a str> {
    data[key]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or(Error::Invalid("Missing file field"))
}

pub fn document_checksum(bytes: &[u8]) -> String {
    super::sha(bytes)
}
