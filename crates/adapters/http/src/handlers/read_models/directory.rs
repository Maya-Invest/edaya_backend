use crate::SchoolStore;
use crate::handlers::people::staff;
use crate::request::body;
use crate::response::render;
use edaya_school::domain::access::authorization::Actor;
use edaya_school::domain::{Error, Result};
use edaya_school::services::Session;
use edaya_school::services::academics::teaching;
use edaya_school::services::read_models::directory;
use edaya_school::services::read_models::profiles;
use serde_json::{Value, json};

pub(super) enum Directory {
    Students,
    Guardians,
    Teachers,
    Staff,
}

pub(super) fn list(
    repo: &impl SchoolStore,
    session: &Session,
    directory: Directory,
    mut values: Value,
) -> Result<Value> {
    let actor = &session.actor;
    for field in ["offset", "limit"] {
        if let Some(n) = values.get_mut(field)
            && let Some(v) = n.as_str()
        {
            *n = json!(
                v.parse::<u32>()
                    .map_err(|_| Error::Invalid("Invalid pagination"))?
            )
        }
    }
    match directory {
        Directory::Staff => staff::directory(repo, session, values),
        Directory::Teachers => {
            let page = teaching::directory(repo, session, body(values)?)?;
            Ok(json!({
                "total": page.total,
                "teachers": page.teachers,
                "assignmentCounts": page.assignment_counts
            }))
        }
        Directory::Guardians => {
            let page = profiles::directory(repo, actor, body(values)?)?;
            Ok(json!({
                "total": page.total,
                "guardiansRaw": page.guardians,
                "linksRaw": page.links,
                "studentsRaw": page.students,
                "enrollmentsRaw": page.enrollments
            }))
        }
        Directory::Students => render(directory::page(repo, actor, body(values)?)?),
    }
}

pub(super) fn members(repo: &impl SchoolStore, actor: &Actor, input: Value) -> Result<Value> {
    Ok(json!({"studentIds":directory::members(repo,actor,body(input)?)?}))
}
