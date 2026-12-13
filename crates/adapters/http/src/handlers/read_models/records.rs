mod fields;
mod filters;

use crate::response::render;
use edaya_school::{
    domain::{Error, Result},
    ports::read_models::{Collection, Reader, Records},
    services::{Session, read_models::records},
};
use percent_encoding::percent_decode_str;
use serde_json::{Value, json};

const INVALID: Error = Error::Invalid("Invalid record selection");

#[derive(Clone, Copy, PartialEq)]
enum Action {
    List,
    One,
    Count,
}

pub(super) fn read(
    repo: &impl Reader,
    session: &Session,
    c: Collection,
    method: &str,
    key: &str,
    input: Value,
) -> Result<Value> {
    let (action, input) = match (method, key) {
        ("GET", id) => {
            let id = percent_decode_str(id).decode_utf8().map_err(|_| INVALID)?;
            (Action::One, json!({"id":id}))
        }
        ("POST", "list") => (Action::List, input),
        ("POST", "one") => (Action::One, input),
        ("POST", "count") => (Action::Count, input),
        _ => return Err(Error::Missing),
    };
    let query = filters::query(&input, c, action)?;
    let result = records::read(repo, &session.actor, c, query)?;
    let rows = match result {
        Records::Marks(items) => render(items)?,
        Records::Sheets(items) => render(items)?,
        Records::Invitations(items) => render(items)?,
        Records::Guardians(items) => render(items)?,
        Records::Links(items) => render(items)?,
        Records::Count(n) => return Ok(json!({"count":n})),
        Records::Students(s) => render(s)?,
        Records::Enrollments(e) => render(e)?,
    };
    if action == Action::One {
        rows.get(0).cloned().ok_or(Error::Missing)
    } else {
        Ok(rows)
    }
}
