//! Provision the selected school from a reservation approved by Platform.
use crate::{
    domain::{
        academics::catalog::*,
        access::authorization::Actor,
        notifications::messaging,
        onboarding::{curriculum::*, *},
        *,
    },
    ports::onboarding::Setup,
    services::{current_session, onboarding::link::Issuer},
};

pub mod claims;
pub mod link;
mod setup;

pub use setup::{SetupContext, apply_structure, execute, invite};

pub fn complete(repo: &impl Setup, actor: &Actor, now: Instant) -> Result<Onboarding> {
    let mut row =
        crate::services::read_models::shell::member(repo, actor, &actor.profile().actor_id)?;
    if row.account_kind != "human" || !row.is_active {
        return Err(Error::Forbidden);
    }
    row.onboarding_max_reached_step = Some(4);
    row.onboarding_wizard_completed_at.get_or_insert(now);
    repo.store_member(&row)?;
    crate::services::read_models::shell::onboarding(repo, actor)
}
