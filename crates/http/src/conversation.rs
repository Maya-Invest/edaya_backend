use super::{Error, Instant, Result, Value, body, json, render};
use edaya_application::{
    Session,
    conversation::{Conversations, Threads},
};
use edaya_domain::conversation::Command;
pub fn handle(
    repo: &impl Threads,
    session: &Session,
    method: &str,
    path: &str,
    input: Value,
    now: Instant,
) -> Result<Value> {
    let service = Conversations::open(repo, &session.actor, now)?;
    match (method, path) {
        ("GET", "/core/inbox/unread-conversations") => {
            Ok(json!({"count":service.counts()?.unread}))
        }
        ("GET", "/core/inbox/unresolved-count") => {
            Ok(json!({"count":service.counts()?.unresolved}))
        }
        ("POST", "/core/queries/list-conversation-recipients") => {
            render(service.recipients(body(input)?)?)
        }
        ("POST", "/core/queries/list-teacher-guardian-recipients") => {
            Ok(json!({"guardians":service.guardians(body(input)?)?}))
        }
        ("POST", "/core/queries/list-conversations") => render(service.list(body(input)?)?),
        ("POST", "/core/queries/get-conversation") => render(service.get(body(input)?)?),
        ("POST", "/core/commands/mark-conversation-read") => render(service.mark(body(input)?)?),
        ("POST", "/core/commands/start-conversation") => {
            render(service.execute(Command::Start(body(input)?))?)
        }
        ("POST", "/core/commands/start-teacher-conversation") => {
            render(service.execute(Command::Teacher(body(input)?))?)
        }
        ("POST", "/core/commands/reply-conversation") => {
            render(service.execute(Command::Reply(body(input)?))?)
        }
        ("POST", "/core/commands/resolve-conversation") => {
            render(service.execute(Command::Resolve(body(input)?))?)
        }
        _ => Err(Error::Missing),
    }
}
