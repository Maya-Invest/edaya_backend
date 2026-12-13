//! Dispatch after session and school-policy checks. External file effects are
//! also recognized by the Worker before handing off to object storage.
pub mod files;
mod history;
mod issuance;
mod papers;
mod validation;

use crate::{request::body, response::render};
use edaya_school::{
    domain::{Error, Instant, Result},
    ports::documents::Documents,
    services::{Session, documents as app},
};
use ring::digest::{SHA256, digest};
use serde_json::Value;
use std::fmt::Write;

pub(crate) enum Route<'a> {
    Templates,
    History,
    Get,
    Issue,
    Correct,
    Retry,
    Void,
    Batch,
    Papers,
    Entity(&'a str, &'a str),
    File(files::Action<'a>),
}

pub(crate) fn route<'a>(method: &'a str, path: &'a str) -> Option<Route<'a>> {
    use Route::*;
    Some(match (method, path) {
        ("GET", "/core/guardian/child/papers") => Papers,
        ("POST", "/core/queries/list-document-templates") => Templates,
        ("POST", "/core/queries/list-document-issuances") => History,
        ("POST", "/core/queries/get-document-issuance") => Get,
        ("POST", "/core/commands/request-document-issuance") => Issue,
        ("POST", "/core/commands/request-document-issuance-batch") => Batch,
        ("POST", "/core/commands/retry-document-issuance") => Retry,
        ("POST", "/core/commands/correct-document-issuance") => Correct,
        ("POST", "/core/commands/void-document-issuance") => Void,
        _ => {
            if let Some(action) = path.strip_prefix("/core/entities/document-issuances/") {
                Entity(method, action)
            } else {
                File(files::route(method, path)?)
            }
        }
    })
}

impl Route<'_> {
    pub(crate) fn handle(
        self,
        repo: &impl Documents,
        s: &Session,
        input: Value,
        max: u32,
        now: Instant,
    ) -> Result<Value> {
        match self {
            Self::Templates => render(app::catalog(repo, s)?),
            Self::History => render(app::list(repo, s, body(input)?)?),
            Self::Get => render(app::get(
                repo,
                s,
                input["id"]
                    .as_str()
                    .ok_or(Error::Invalid("Missing document id"))?,
            )?),
            Self::Issue | Self::Correct => render(app::issue(
                repo,
                s,
                body(input)?,
                matches!(self, Self::Correct),
                now,
            )?),
            Self::Void | Self::Retry => render(app::manage(
                repo,
                s,
                body(input)?,
                matches!(self, Self::Retry),
                now,
            )?),
            Self::Batch => issuance::batch(repo, s, input, now),
            Self::Papers => papers::page(repo, s, input),
            Self::Entity(method, action) => history::entity(repo, s, method, action, input),
            Self::File(action) => action.handle(repo, s, input, max, now),
        }
    }
}

pub(crate) fn sha(data: &[u8]) -> String {
    let mut hex = String::with_capacity(64);
    for byte in digest(&SHA256, data).as_ref() {
        write!(hex, "{byte:02x}").expect("writing to a string");
    }
    hex
}
