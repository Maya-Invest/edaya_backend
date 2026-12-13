use crate::request::body;
use crate::response::render;
use edaya_platform::domain::support::*;
use edaya_platform::domain::{Error, Instant, Principal, Result};
use edaya_platform::{ports::Administration, services::support::Support};
use serde_json::{Value, json};

pub fn handle(
    repo: &impl Administration,
    p: &Principal,
    manager: Option<Manager>,
    path: &str,
    mut input: Value,
    now: Instant,
) -> Result<Value> {
    let local = manager.is_some();
    let service = Support::open(repo, p, manager, now)?;
    let invalid = Error::Invalid("Invalid support request");
    let mut view = None;
    let command = match path {
        "context" if local && input == json!({}) => return render(service.context()?),
        "list" | "grants" => {
            if (local || path == "grants") && input.get("unresolved").is_some() {
                return Err(invalid);
            }
            let q = body(input)?;
            return if path == "list" {
                Ok(json!({"items":service.list(q)?}))
            } else {
                Ok(json!({"items":service.grants(q)?}))
            };
        }
        "create" => {
            if local {
                if input.get("schoolId").is_some() {
                    return Err(invalid);
                }
                input
                    .as_object_mut()
                    .ok_or(invalid)?
                    .insert("schoolId".into(), render(&service.context()?.school_id)?);
            }
            Command::Create(body(input)?)
        }
        "reply" => {
            if local && input.get("internal").is_some() {
                return Err(invalid);
            }
            Command::Reply(body(input)?)
        }
        "update" if !local => {
            if input.get("assigneeId").is_none() {
                return Err(invalid);
            }
            Command::Update(body(input)?)
        }
        "request-access" if !local => Command::Request(body(input)?),
        "decide-access" => Command::Decide(body(input)?),
        "read" if !local => return render(service.permit(&body(input)?)?),
        "finish" if !local => {
            let (read, data) = body(input)?;
            view = Some(data);
            Command::Read(read)
        }
        _ => return Err(Error::Missing),
    };
    match service.execute(command, view)? {
        Change::Case(c) => render(c),
        Change::Grant(g) => render(g),
        Change::Read(_, s) => render(s),
    }
}
