//! Social invitation linking. The host binds these calls to the same authenticated
//! Identity flow and opens a separate transaction for each owner.
use edaya_identity::domain::{Fault, Result};
use edaya_kernel::{Assurance, Principal, SubjectId};
use edaya_school::domain::onboarding::link::SessionInvite;

#[derive(serde::Deserialize, PartialEq)]
pub enum Stage {
    #[serde(rename = "school_link_required")]
    School,
    #[serde(rename = "identity_link_required")]
    Identity,
}

#[derive(Debug, PartialEq)]
pub enum SchoolAcceptance {
    Accepted,
    Rejected,
    Indeterminate(Fault),
}

pub trait SchoolLink {
    async fn eligible(&mut self) -> Result<Vec<SessionInvite>>;
    async fn select(&mut self, id: &str) -> Result<()>;
    async fn accept(&mut self, principal: Principal, id: &str) -> SchoolAcceptance;
    async fn acknowledge(&mut self, id: &str) -> Result<()>;
}

pub async fn link_school(
    host: &mut impl SchoolLink,
    subject: SubjectId,
    stage: Stage,
    selected: Option<&str>,
    id: &str,
) -> Result<SchoolAcceptance> {
    match selected {
        Some(original) if original != id => return Ok(SchoolAcceptance::Rejected),
        Some(_) if stage == Stage::Identity => return Ok(SchoolAcceptance::Accepted),
        // Accepted invitations leave the eligible list. Replay by ID so School
        // can check the current contact and the original accepting subject.
        Some(_) => {}
        None => {
            if !host.eligible().await?.iter().any(|row| row.id == id) {
                return Ok(SchoolAcceptance::Rejected);
            }
            host.select(id).await?;
        }
    }
    let principal = Principal {
        subject,
        assurance: Assurance::Verified,
        teacher_scope: None,
    };
    let outcome = host.accept(principal, id).await;
    if outcome == SchoolAcceptance::Accepted {
        host.acknowledge(id).await?;
    }
    Ok(outcome)
}
