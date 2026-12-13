//! Keep the solver and the large public response outside School storage operations.
use super::*;
use edaya_http::timetable_generation::Snapshot;
use edaya_school::domain::timetable::calendar::LessonSession;

pub(super) const PREPARE: &str = "/timetable/prepare";
pub(super) const COMMIT: &str = "/timetable/commit";

#[derive(serde::Serialize, Deserialize)]
pub(super) struct Commit<T = Vec<LessonSession>> {
    pub request: SchoolRequest,
    pub revision: Vec<u8>,
    pub sessions: Vec<T>,
}

pub(super) async fn generate(env: &Env, mut request: SchoolRequest) -> Result<Response> {
    let schools = env.durable_object("SCHOOLS")?;
    let mut response = internal_at(
        schools.get_by_name(request.school.as_str())?,
        PREPARE,
        serde_json::to_string(&request)?,
    )
    .await?;
    if response.status_code() != 200 {
        return Ok(response);
    }
    let Snapshot { input, revision } = response.json().await?;
    let one = input.command.class_group_id.is_some();
    let result = match input.plan(now(), edaya_sqlite::generate_id) {
        Ok(plan) => plan,
        Err(error) => return reply(Err(error)),
    };
    drop(input);

    // Policy and school permissions may have changed during a long solve.
    routing::load_policy(env, &mut request).await?;
    let stub = schools.get_by_name(request.school.as_str())?;
    let commit = Commit {
        request,
        revision,
        sessions: result.class_groups.iter().map(|g| &g.sessions).collect(),
    };
    let saved = internal_at(stub, COMMIT, serde_json::to_string(&commit)?).await?;
    if saved.status_code() != 200 {
        return Ok(saved);
    }
    let mut response = if one {
        let Some(group) = result.class_groups.first() else {
            return reply(Err(Error::Storage));
        };
        Response::from_json(group)?
    } else {
        Response::from_json(&result)?
    };
    response.headers_mut().set("Cache-Control", "no-store")?;
    Ok(response)
}
