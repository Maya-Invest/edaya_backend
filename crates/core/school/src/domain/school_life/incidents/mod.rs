use crate::domain::academics::academic;
use crate::domain::*;

fn nullable<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Option<T>>, D::Error> {
    Option::deserialize(d).map(Some)
}

pub fn required(s: &str) -> Result<String> {
    let s = s.trim();
    if s.is_empty() {
        return Err(Error::Invalid("Empty incident field"));
    }
    Ok(s.into())
}
pub fn note(s: Option<String>) -> Result<Option<String>> {
    s.map(|v| required(&v)).transpose()
}

mod records;
mod review;
mod sanctions;

pub use records::{
    ActionKind, ActionStatus, Category, Incident, Involvement, Linked, Participant, Record, Role,
    Update,
};
pub use review::{Decision, Edit, Event, Follow, Payload, Proposal, Snapshot, State, Takeover};
pub use sanctions::{
    Applied, Assign, Configure, Decisions, DisciplinaryAction, Outcomes, Resolve, Sanction,
    SetStatus,
};
