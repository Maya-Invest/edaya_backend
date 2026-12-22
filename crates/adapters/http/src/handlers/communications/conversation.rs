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
        action => apply(&service, operation(action, input)?),
    }
}

use edaya_school::{
    domain::{
        Error,
        communications::conversation::{DetailQuery, Read},
    },
    services::communications::conversation::Permit,
};

#[derive(serde::Serialize, serde::Deserialize)]
enum Operation {
    Detail(DetailQuery),
    Mark(Read),
    Change(Command),
}

fn operation(action: Action, input: Value) -> Result<Operation> {
    use Action::*;
    Ok(match action {
        Detail => Operation::Detail(body(input)?),
        MarkRead => Operation::Mark(body(input)?),
        Start => Operation::Change(Command::Start(body(input)?)),
        StartTeacher => Operation::Change(Command::Teacher(body(input)?)),
        Reply => Operation::Change(Command::Reply(body(input)?)),
        Resolve => Operation::Change(Command::Resolve(body(input)?)),
        _ => return Err(Error::Forbidden),
    })
}

fn apply<R: Threads>(service: &Conversations<'_, R>, op: Operation) -> Result<Value> {
    match op {
        Operation::Detail(q) => render(service.get(q)?),
        Operation::Mark(q) => render(service.mark(q)?),
        Operation::Change(cmd) => render(service.execute(cmd)?),
    }
}

/// Private transport only. The operation travels with its verified actor and thread.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct AuthorizedThread {
    permit: Permit,
    operation: Operation,
}

impl AuthorizedThread {
    pub fn prepare(
        repo: &impl crate::SchoolStore,
        mut req: crate::SchoolRequest,
        id: &str,
        now: Instant,
    ) -> Result<Self> {
        let Some(super::Route::Conversation(action)) = super::route(&req.method, &req.path) else {
            return Err(Error::Forbidden);
        };
        let session = req.scope(now)?.authorize(repo)?;
        let service = Conversations::open(repo, &session.actor, now)?;
        let mut operation = operation(action, std::mem::take(&mut req.body))?;
        let command = match &mut operation {
            Operation::Change(cmd) => Some(cmd),
            _ => None,
        };
        let permit = service.authorize_thread(id, command)?;
        Ok(Self { permit, operation })
    }

    pub fn execute(self, repo: &impl Threads) -> Result<Value> {
        apply(&Conversations::resume(repo, &self.permit)?, self.operation)
    }
}
