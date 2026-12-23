//! A delivery belongs to exactly one school profile.
use crate::domain::{Instant, Profile};
pub use edaya_kernel::delivery::{
    Attempt, Channel, ChannelKind, Confirmation, Delivery, Filter, Inspection, Job, Lookup,
    Message, Outcome, Page, Receipt, Row, Snapshot, Status, Summary, Trail, advances_receipt,
    mask_contact,
};
use serde::{Deserialize, Serialize};

pub fn belongs_to(row: &Message, p: &Profile) -> bool {
    row.subject_id == p.subject_id
        && row.summary.school_id == p.school_id
        && row.summary.recipient_kind == Some(p.kind)
        && row.summary.recipient_id.as_ref() == Some(&p.actor_id)
}

pub fn mark_read(row: &mut Message, now: Instant) -> bool {
    let s = &mut row.summary;
    if s.status == Status::Read {
        return false;
    }
    s.status = Status::Read;
    s.sent_at.get_or_insert(now);
    s.read_at = Some(now);
    s.updated_at = now;
    true
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Read {
    pub delivery_id: String,
    pub read_at: Option<Instant>,
}
#[derive(Serialize, Deserialize)]
pub struct Preview {
    pub id: String,
    pub title: String,
    pub preview: String,
    pub status: Status,
    pub at: String,
}
