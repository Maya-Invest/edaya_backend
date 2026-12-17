//! Import templates, validation, execution and exports.

use crate::{
    domain::{
        ActorId, Error, Instant, Kind, Principal, Result, SchoolId, YearId,
        access::authorization::{Actor, imports as auth},
        imports::*,
    },
    ports::imports::Imports,
    services::Session,
};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

macro_rules! decode {
    ($v:expr) => {
        serde_json::from_value($v).map_err(|_| Error::Invalid("Invalid import fields"))?
    };
}

mod batch_access;
mod commands;
mod execute;
mod output;
mod preview;
mod queries;

use batch_access::{batch, date, year};
use preview::Facts;

pub use commands::{authorize, cancel, create, settings, submit};
pub use execute::{advance, failed};
pub use output::{export, report, template};
pub use preview::{Resolution, candidates, confirm, resolve, validate};
pub use queries::{detail, history, status};

pub fn authorize_upload(
    repo: &impl Imports,
    actor: &Actor,
    input: &Upload,
    now: Instant,
) -> Result<String> {
    let batch = authorize(repo, actor, input)?;
    let revision = repo.import_id();
    repo.reserve_upload(&batch.id, &revision, now)?;
    Ok(revision)
}
pub fn progress(
    repo: &impl Imports,
    actor: &Actor,
    id: &str,
) -> Result<(Batch, Counts, u32, Option<String>)> {
    let (batch, counts) = status(repo, actor, id)?;
    let (version, updated) = repo.import_progress(id)?;
    Ok((batch, counts, version, updated))
}

/// Bind a newly committed revision. A deduplicated source remains eligible
/// for disposal, since its bytes are not referenced by the returned file.
pub fn commit_upload(
    repo: &impl Imports,
    actor: &Actor,
    input: Upload,
    parsed: Parsed,
    sha: String,
    revision: String,
    at: Instant,
) -> Result<FileRevision> {
    let file = submit(repo, actor, input, parsed, sha, revision.clone(), at)?;
    if file.id == revision {
        repo.bind_upload(&file.batch_id, &file.id)?;
    }
    Ok(file)
}
