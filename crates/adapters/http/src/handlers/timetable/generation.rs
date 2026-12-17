//! Public command parsing and the private Worker/School planning boundary.
use crate::{SchoolRequest, SchoolStore, request::body};
use edaya_school::{
    domain::{
        Error, Instant, Result,
        timetable::{calendar::LessonSession, planning},
    },
    services::timetable::scheduling as app,
};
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

pub use edaya_application::timetable::Snapshot;

fn load(repo: &impl SchoolStore, req: SchoolRequest, now: Instant) -> Result<app::Generation> {
    if !accepts(&req.method, &req.path) {
        return Err(Error::Missing);
    }
    let session = req.scope(now)?.authorize(repo)?;
    app::prepare_generation(repo, &session.actor, command(&req.path, req.body)?)
}

pub fn prepare(repo: &impl SchoolStore, req: SchoolRequest, now: Instant) -> Result<Snapshot> {
    edaya_application::timetable::snapshot(load(repo, req, now)?)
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
    edaya_application::timetable::commit(repo, &current, expected, sessions, now)
}
