//! Apply the ownership transfer within the school transaction.
use crate::domain::{
    academics::catalog::StaffMember,
    onboarding::claims::{Decision, Transfer},
    *,
};
use crate::ports::onboarding::Ownership;

pub fn apply(repo: &impl Ownership, plan: &Transfer) -> Result<Decision> {
    if let Some(d) = repo.ownership_receipt(plan)? {
        return Ok(d);
    }
    let result = change_owner(repo, plan)?;
    repo.store_receipt(plan, result)?;
    Ok(result)
}
fn change_owner(repo: &impl Ownership, plan: &Transfer) -> Result<Decision> {
    let mut school = repo.school_info()?;
    let subject = &plan.command.subject_id;
    if school.id != plan.school
        || school.owner_subject_id.as_ref() != Some(&plan.outgoing)
        || subject == &plan.outgoing
    {
        return Ok(Decision::Unavailable);
    }
    let members = repo.members()?;
    let mut incoming = None;
    for member in &members {
        if member.school_id != school.id {
            return Err(Error::Storage);
        }
        if member.subject_id.as_ref() == Some(subject) {
            if !member.is_active || member.account_kind != "human" {
                return Ok(Decision::Inactive);
            }
            if incoming.is_none() {
                incoming = Some(member.clone())
            }
        }
    }
    let member = match incoming {
        Some(m) => m,
        None => StaffMember {
            id: repo.actor_id()?,
            school_id: school.id.clone(),
            first_name: "Owner".into(),
            last_name: "Account".into(),
            email: Some(plan.email.clone()),
            subject_id: Some(subject.clone()),
            account_kind: "human".into(),
            is_active: true,
            created_at: plan.started,
            identifier: None,
            photo_url: None,
            phone: None,
            notification_email: None,
            notification_phone: None,
            name: None,
            short_name: None,
            service_id: None,
            created_by_subject_id: None,
            service_elevated: false,
            onboarding_wizard_completed_at: None,
            onboarding_max_reached_step: None,
            profile_role: None,
        },
    };
    if !plan.retain {
        for mut old in members
            .into_iter()
            .filter(|m| m.subject_id.as_ref() == Some(&plan.outgoing))
        {
            old.is_active = false;
            repo.store_member(&old)?;
        }
    }
    school.owner_subject_id = Some(subject.clone());
    school.pending_owner_staff_id = None;
    repo.store_member(&member)?;
    repo.save_owner(&school, &member)?;
    Ok(Decision::Accepted)
}
