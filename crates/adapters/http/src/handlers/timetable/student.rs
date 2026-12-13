use crate::SchoolStore;
use crate::request::body;
use crate::response::render;
use edaya_school::domain::access::authorization::Actor;
use edaya_school::domain::{Instant, Result};
use edaya_school::services::read_models::home;
use serde_json::{Value, json};

pub(crate) fn schedule(
    repo: &impl SchoolStore,
    actor: &Actor,
    input: Value,
    now: Instant,
) -> Result<Value> {
    let mut raw = input;
    for key in ["startDate", "endDate"] {
        if let Some(value) = raw[key].as_str()
            && let Ok(date) = value.parse::<Instant>()
        {
            raw[key] = json!(date.date_naive());
        }
    }
    let range: edaya_school::domain::read_models::home::Schedule = body(raw)?;
    let mut output =
        json!({"studentId":range.student_id,"startDate":range.start_date,"endDate":range.end_date});
    output["events"] = render(home::timetable(repo, actor, range, now)?)?;
    Ok(output)
}
