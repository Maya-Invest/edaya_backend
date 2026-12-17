//! Keep the solver and the large public response outside School storage operations.
use super::*;
use edaya_http::timetable_generation::Snapshot;
use edaya_school::domain::timetable::calendar::LessonSession;

pub(super) type Saved = (Vec<u8>, Vec<Vec<LessonSession>>);

pub(super) fn reserves(req: &SchoolRequest) -> bool {
    req.method == "POST"
        && (edaya_http::timetable_generation::accepts(&req.method, &req.path)
            || matches!(
                req.path.as_str(),
                "/core/commands/reschedule-occurrence"
                    | "/core/commands/update-lesson-session"
                    | "/core/commands/materialize-schedule"
                    | "/core/commands/cancel-lesson-session"
            ))
}

// An overlapping teacher booking can belong to any academic year. Use the
// school's calendar to check and reserve actual intervals in one transaction.
// Never run the solver here. Its revision covers the complete conflict set.
pub(super) async fn reserve(
    state: &State,
    env: &Env,
    key: Key,
    year: String,
    request: Value,
    commit: Option<Saved>,
) -> Result<Response> {
    let Key::School(id) = &key else {
        return reply(Err(Error::Forbidden));
    };
    let target = Key::SchoolYear(id.clone(), year.clone());
    let policy = access::get(state, env, Key::Platform, "policy").await?;
    let channels = notifications::methods(env);
    let school = SchoolId::new(id).map_err(|_| dispatch::unavailable())?;
    let recipient = school.clone();
    let at = now();
    wake_before(state, 1000).await?;
    let response = access::before_commit(state, env, Some(target), move |db| {
        access::check(&db, &policy.ticket)?;
        let mut req: SchoolRequest =
            serde_json::from_value(request.clone()).map_err(|_| Error::Storage)?;
        if req.school != school
            || !reserves(&req)
            || !annual::accepts(&req.method, &req.path)
            || req.year.as_ref().is_some_and(|y| y.as_str() != year)
            || annual::selector(&req)
                .resolve(&db)?
                .is_some_and(|y| y != year)
        {
            return Err(Error::Forbidden);
        }
        req.policy =
            Some(serde_json::from_value(policy.payload.clone()).map_err(|_| Error::Storage)?);
        let repo = Store::open(&db, &school)?;
        let value = if edaya_http::timetable_generation::accepts(&req.method, &req.path) {
            let Some((expected, sessions)) = &commit else {
                return serde_json::to_value(edaya_http::timetable_generation::prepare(
                    &repo, req, at,
                )?)
                .map_err(|_| Error::Storage);
            };
            edaya_http::timetable_generation::commit(&repo, req, at, expected, sessions)?;
            Value::Null
        } else {
            if commit.is_some() {
                return Err(Error::Forbidden);
            }
            let methods = domain::communications::DeliveryMethods {
                email: channels.email,
                business: channels.business.clone(),
                invitation: channels.invitation.clone(),
            };
            edaya_http::with_delivery(&repo, req, at, None, methods)?
        };
        edaya_sqlite::partition::Partition::open(&db, &key)?.scheduled(&year)?;
        Ok(value)
    })
    .await?;
    if response.status_code() == 200 && providers::available(env) {
        dispatch::after_commit(env, state, Some(&recipient)).await;
    }
    Ok(response)
}

#[derive(serde::Serialize, Deserialize)]
pub(super) struct Commit<T = Vec<LessonSession>> {
    pub request: SchoolRequest,
    pub revision: Vec<u8>,
    pub sessions: Vec<T>,
}

use super::remote::{Failure, Remote, checked, respond};
struct Planning<'a> {
    env: &'a Env,
    target: Key,
    request: SchoolRequest,
}
impl edaya_application::timetable::TimetablePlanning for Planning<'_> {
    type Error = Failure;
    fn now(&self) -> Instant {
        now()
    }
    fn next_id(&self) -> String {
        edaya_sqlite::generate_id()
    }
    async fn prepare(&mut self) -> Remote<Snapshot> {
        let command = partition::Command::Execute(serde_json::to_value(&self.request)?);
        Ok(
            checked(partition::send(self.env, self.target.clone(), command).await?)?
                .json()
                .await?,
        )
    }
    async fn commit(&mut self, revision: Vec<u8>, sessions: Vec<&[LessonSession]>) -> Remote<()> {
        let encoded =
            serde_json::json!({"request":self.request,"revision":revision,"sessions":sessions});
        checked(
            partition::send(
                self.env,
                self.target.clone(),
                partition::Command::CommitTimetable(encoded),
            )
            .await?,
        )?;
        Ok(())
    }
}
pub(super) async fn generate(env: &Env, target: Key, request: SchoolRequest) -> Result<Response> {
    let (one, result) = match edaya_application::timetable::generate(&mut Planning {
        env,
        target,
        request,
    })
    .await
    {
        Ok(v) => v,
        Err(e) => return respond(Err(e)),
    };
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
