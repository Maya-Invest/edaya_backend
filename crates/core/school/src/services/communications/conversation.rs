//! A request shares its School access scope and the availability of Staff replies.
mod commands;
mod permits;
mod queries;
mod recipients;

pub use permits::Permit;

use crate::domain::access::authorization::{Actor, conversation as policy};
use crate::domain::{Error, Instant, Kind, Result, communications::conversation::*};
use crate::ports::communications::Threads;
use std::cell::OnceCell;

pub struct Conversations<'a, R> {
    repo: &'a R,
    authority: Authority<'a>,
    scope: Scope<'a>,
    staff_availability: OnceCell<bool>,
}

enum Authority<'a> {
    Session(&'a Actor),
    Thread(&'a Permit),
}

const UNAVAILABLE: &str = "School messaging is currently unavailable";

fn check_id(value: &str) -> Result<()> {
    if value.trim().is_empty() || value.encode_utf16().count() > 200 {
        return Err(Error::Invalid("Invalid conversation identifier"));
    }
    Ok(())
}

impl<'a, R: Threads> Conversations<'a, R> {
    pub fn open(repo: &'a R, actor: &'a Actor, now: Instant) -> Result<Self> {
        let p = actor.profile();
        let human = p.kind != Kind::Staff
            || repo
                .staff(&p.actor_id)?
                .is_some_and(|m| m.account_kind == "human");
        Ok(Self {
            repo,
            authority: Authority::Session(actor),
            scope: policy::scope(actor, human, now)?,
            staff_availability: OnceCell::new(),
        })
    }
}
