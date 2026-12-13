//! Confirm manager authority in the school and restrict the support view to the permit.
use crate::{
    domain::{Error, Result, access::authorization::Actor},
    ports::access::Profiles,
    services::read_models::shell,
};
use edaya_kernel::support::*;

pub fn manager(store: &impl Profiles, actor: &Actor) -> Result<Manager> {
    let p = actor.profile();
    let member = shell::member(store, actor, &p.actor_id)?;
    if member.account_kind != "human" || !member.is_active {
        return Err(Error::Forbidden);
    }
    Ok(Manager {
        school_id: p.school_id.clone(),
        staff_id: p.actor_id.clone(),
        subject: p.subject_id.clone(),
        configure: actor.school_grant("ACCESS_CONTROL_MANAGE"),
    })
}
pub fn view(store: &impl Profiles, permit: Permit) -> Result<View> {
    if store.school_info()?.id != permit.school {
        return Err(Error::Forbidden);
    }
    Ok(match permit.action {
        Action::Summary => View::Summary,
        Action::Structure => View::Structure(Structure {
            academic_years: store.school_years()?.len() as u64,
            grade_levels: store.grades()?.len() as u64,
            class_groups: store.classes()?.len() as u64,
        }),
        Action::Onboarding => {
            let owner = store.members()?.into_iter().find(|m| {
                m.school_id == permit.school && m.subject_id.as_ref() == Some(&permit.owner)
            });
            View::Onboarding(Onboarding {
                completed: owner
                    .as_ref()
                    .is_some_and(|m| m.onboarding_wizard_completed_at.is_some()),
                step: owner
                    .and_then(|m| m.onboarding_max_reached_step)
                    .unwrap_or(1),
            })
        }
    })
}
