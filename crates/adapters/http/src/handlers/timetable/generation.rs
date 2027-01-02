//! Public command parsing and the private Worker/School planning boundary.
use crate::{SchoolRequest, request::body, response::render};
use edaya_school::{
    domain::{
        Error, Instant, Result,
        access::authorization::Actor,
        timetable::{calendar::LessonSession, planning},
    },
    ports::{
        access::Profiles,
        notifications::Notifications,
        people::IdGenerator,
        timetable::{GenerationInputs, LessonReplacement},
    },
    services::timetable::scheduling as app,
};
use serde_json::{Value, json};

const CLASS: &str = "/core/commands/generate-class-group-timetable";
const SCHOOL: &str = "/core/commands/generate-school-timetable";

pub fn accepts(method: &str, path: &str) -> bool {
    method == "POST" && matches!(path, CLASS | SCHOOL)
}

fn command(path: &str, mut q: Value) -> Result<planning::Generate> {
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
    // Only the school command answers with the revision that an acceptance needs.
    if one && (c.preview || c.expected_revision.is_some()) {
        return Err(Error::Invalid("Propose a class with the school command"));
    }
    Ok(c)
}

/// Synchronous dispatch for local hosts. The Worker uses prepare and commit below.
pub(crate) fn handle(
    repo: &(impl GenerationInputs + LessonReplacement + IdGenerator),
    actor: &Actor,
    path: &str,
    body: Value,
    now: Instant,
) -> Result<Value> {
    let command = command(path, body)?;
    let one = command.class_group_id.is_some();
    let mut result = edaya_application::timetable::run(repo, actor, command, now)?;
    if one {
        render(result.class_groups.pop().ok_or(Error::Storage)?)
    } else {
        render(result)
    }
}

pub use edaya_application::timetable::Snapshot;

fn load(
    repo: &(impl Profiles + GenerationInputs),
    req: SchoolRequest,
    now: Instant,
) -> Result<app::Generation> {
    if !accepts(&req.method, &req.path) {
        return Err(Error::Missing);
    }
    let session = req.scope(now)?.authorize(repo)?;
    app::prepare_generation(repo, &session.actor, command(&req.path, req.body)?)
}

pub fn prepare(
    repo: &(impl Profiles + GenerationInputs),
    req: SchoolRequest,
    now: Instant,
) -> Result<Snapshot> {
    edaya_application::timetable::snapshot(load(repo, req, now)?)
}

/// Only the trusted Worker supplies sessions. Public commands accept planning parameters only.
pub fn commit(
    repo: &(impl GenerationInputs + LessonReplacement + Notifications),
    req: SchoolRequest,
    now: Instant,
    expected: &[u8],
    sessions: &[Vec<LessonSession>],
) -> Result<()> {
    let current = load(repo, req, now)?;
    edaya_application::timetable::commit(repo, &current, expected, sessions, now)
}
