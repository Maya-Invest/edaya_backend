//! Public command parsing and the private Worker/School planning boundary.
use crate::{SchoolRequest, SchoolStore, request::body, router::selected_session};
use edaya_school::{
    domain::{
        Error, Instant, Result,
        timetable::{calendar::LessonSession, planning},
    },
    services::timetable::scheduling as app,
};
use ring::digest::{SHA256, digest};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const CLASS: &str = "/core/commands/generate-class-group-timetable";
const SCHOOL: &str = "/core/commands/generate-school-timetable";

pub fn accepts(method: &str, path: &str) -> bool {
    method == "POST" && matches!(path, CLASS | SCHOOL)
}

pub(super) fn command(path: &str, mut q: Value) -> Result<planning::Generate> {
    for key in ["startDate", "endDate"] {
        if let Some(value) = q[key].as_str()
            && let Ok(v) = value.parse::<Instant>()
        {
            q[key] = json!(v.date_naive())
        }
    }
    let c: planning::Generate = body(q)?;
    let one = path == CLASS;
    if one != c.class_group_id.is_some() || one && c.class_group_ids.is_some() {
        return Err(Error::Invalid("Invalid timetable target"));
    }
    Ok(c)
}

#[derive(Serialize, Deserialize)]
pub struct Snapshot {
    pub input: planning::Input,
    pub revision: Vec<u8>,
}

fn load(repo: &impl SchoolStore, req: SchoolRequest, now: Instant) -> Result<app::Generation> {
    if !accepts(&req.method, &req.path) {
        return Err(Error::Missing);
    }
    let session = selected_session(repo, &req, now)?;
    if !req.policy.ok_or(Error::Forbidden)?.active {
        return Err(Error::Suspended);
    }
    app::prepare_generation(repo, &session.actor, command(&req.path, req.body)?)
}

fn revision(generation: &app::Generation) -> Result<Vec<u8>> {
    let bytes = serde_json::to_vec(generation).map_err(|_| Error::Storage)?;
    Ok(digest(&SHA256, &bytes).as_ref().to_vec())
}

pub fn prepare(repo: &impl SchoolStore, req: SchoolRequest, now: Instant) -> Result<Snapshot> {
    let generation = load(repo, req, now)?;
    Ok(Snapshot {
        revision: revision(&generation)?,
        input: generation.input,
    })
}

/// Only the trusted Worker supplies sessions. Public commands accept planning parameters only.
pub fn commit(
    repo: &impl SchoolStore,
    req: SchoolRequest,
    now: Instant,
    expected: &[u8],
    sessions: &[Vec<LessonSession>],
) -> Result<()> {
    let current = load(repo, req, now)?;
    if revision(&current)? != expected {
        return Err(Error::Conflict(
            "TIMETABLE_INPUT_CHANGED",
            "The timetable or its inputs changed during generation. Generate again.".into(),
        ));
    }
    current.apply(repo, sessions.iter().map(Vec::as_slice))?;
    edaya_school::services::notifications::materialize(repo, now)
}
