use crate::{request::body, response::render};
use edaya_school::{
    domain::{
        Instant, Result, access::authorization::Actor, communications::conversation::Command,
    },
    ports::communications::Threads,
    services::communications::conversation::Conversations,
};
use serde_json::{Value, json};

pub(crate) enum Action {
    Unread,
    Unresolved,
    Recipients,
    Guardians,
    List,
    Detail,
    MarkRead,
    Start,
    StartTeacher,
    Reply,
    Resolve,
}

pub(super) fn handle(
    repo: &impl Threads,
    actor: &Actor,
    action: Action,
    input: Value,
    now: Instant,
) -> Result<Value> {
    use Action::*;
    let service = Conversations::open(repo, actor, now)?;
    match action {
        Unread => Ok(json!({"count":service.counts()?.unread})),
        Unresolved => Ok(json!({"count":service.counts()?.unresolved})),
        Recipients => render(service.recipients(body(input)?)?),
        Guardians => Ok(json!({"guardians":service.guardians(body(input)?)?})),
        List => render(service.list(body(input)?)?),
        Detail => render(service.get(body(input)?)?),
        MarkRead => render(service.mark(body(input)?)?),
        Start => render(service.execute(Command::Start(body(input)?))?),
        StartTeacher => render(service.execute(Command::Teacher(body(input)?))?),
        Reply => render(service.execute(Command::Reply(body(input)?))?),
        Resolve => render(service.execute(Command::Resolve(body(input)?))?),
    }
}
