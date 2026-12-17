//! Recoverable school creation. Each write port commits before returning.
use edaya_kernel::{Assurance, Error, Principal, Result, SchoolId};
use edaya_platform::domain::{Effective, onboarding::Admission};
use edaya_school::domain::onboarding::{Command, Created, curriculum::Dataset};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub struct Submission {
    pub command: Command,
    pub snapshot: Option<Dataset>,
    pub digest: String,
}

/// A reservation may be released only when the owner confirms rollback.
#[derive(Debug, PartialEq)]
pub enum ProvisionFailure<E> {
    Rejected(E),
    Unknown(E),
}

pub trait SchoolProvisioning {
    type Failure: From<Error>;
    fn require_strong(&self) -> bool;
    type Published;
    async fn primary_email(
        &mut self,
        principal: &Principal,
    ) -> std::result::Result<Option<String>, Self::Failure>;
    async fn reserve(
        &mut self,
        principal: &Principal,
        email: Option<String>,
        selected: Option<&str>,
        input: &Submission,
    ) -> std::result::Result<(Admission, Box<Effective>), Self::Failure>;
    async fn provision(
        &mut self,
        principal: &Principal,
        plan: &Admission,
        policy: Box<Effective>,
        input: Submission,
    ) -> std::result::Result<Created, ProvisionFailure<Self::Failure>>;
    async fn release(
        &mut self,
        principal: &Principal,
        plan: &Admission,
    ) -> std::result::Result<(), Self::Failure>;
    async fn ensure_ready(&mut self, school: &SchoolId) -> std::result::Result<(), Self::Failure>;
    async fn publish(
        &mut self,
        principal: &Principal,
        plan: Admission,
        created: Created,
    ) -> std::result::Result<Self::Published, Self::Failure>;
}

pub fn check_assurance(p: &Principal, require_strong: bool) -> Result<()> {
    if p.teacher_scope.is_some() || (require_strong && p.assurance != Assurance::Strong) {
        return Err(Error::Forbidden);
    }
    Ok(())
}

pub async fn create<P: SchoolProvisioning>(
    host: &mut P,
    principal: &Principal,
    selected: Option<&str>,
    input: Submission,
) -> std::result::Result<P::Published, P::Failure> {
    check_assurance(principal, host.require_strong())?;
    let email = host.primary_email(principal).await?;
    let (plan, policy) = host.reserve(principal, email, selected, &input).await?;
    let created = match host.provision(principal, &plan, policy, input).await {
        Ok(created) => created,
        Err(ProvisionFailure::Rejected(error)) => {
            if !plan.existing {
                host.release(principal, &plan).await?;
            }
            return Err(error);
        }
        Err(ProvisionFailure::Unknown(error)) => return Err(error),
    };
    if !plan.existing {
        host.ensure_ready(&plan.school).await?;
    }
    host.publish(principal, plan, created).await
}

pub trait Wizard {
    type Failure;
    type Status;
    async fn complete_local(&mut self) -> std::result::Result<Self::Status, Self::Failure>;
    async fn ensure_ready(&mut self) -> std::result::Result<(), Self::Failure>;
    async fn project_completion(&mut self) -> std::result::Result<(), Self::Failure>;
}

pub async fn complete<W: Wizard>(host: &mut W) -> std::result::Result<W::Status, W::Failure> {
    let status = host.complete_local().await?;
    host.ensure_ready().await?;
    host.project_completion().await?;
    Ok(status)
}

use edaya_kernel::Instant;
use edaya_platform::{
    domain::onboarding::{Application, Publication},
    ports::{Credentials, onboarding::Admissions},
    services::{
        capabilities,
        onboarding::{Applicant, admit, publish},
    },
};

impl Submission {
    pub fn normalized(
        mut command: Command,
        dataset: Option<Dataset>,
        snapshot: bool,
    ) -> Result<Self> {
        command.normalize()?;
        let bytes = serde_json::to_vec(&(&command, &dataset)).map_err(|_| Error::Storage)?;
        let digest = crate::checksum(bytes);
        Ok(Self {
            command,
            snapshot: if snapshot { dataset } else { None },
            digest,
        })
    }
}

/// Local participant operations are shared by RPC and in-process adapters.
pub fn reserve(
    repo: &impl Admissions,
    caller: Applicant<'_>,
    command: &Command,
    now: Instant,
) -> Result<(Admission, Effective)> {
    let application = Application {
        id: command.registration.id.clone(),
        owner_staff_id: command.registration.owner_staff_id.clone(),
        creation_invitation_id: command.registration.creation_invitation_id.clone(),
        has_draft: command.draft.is_some(),
    };
    let plan = admit(repo, caller, &application, now)?;
    let policy = capabilities(repo, &plan.school)?;
    Ok((plan, policy))
}

pub fn publish_created(
    repo: &impl Admissions,
    p: &Principal,
    plan: &Admission,
    created: &Created,
    credentials: &impl Credentials,
) -> Result<()> {
    if plan.subject != p.subject {
        return Err(Error::Forbidden);
    }
    let school = &created.school;
    let publication = Publication {
        id: school.id.clone(),
        owner_subject_id: school.owner_subject_id.clone(),
        name: school.name.clone(),
        short_name: school.short_name.clone(),
        country: school.country.clone(),
        city: school.city.clone(),
        created_at: school.created_at,
        completed: created.result.is_some(),
    };
    publish(repo, plan, &publication, credentials)
}

pub fn release(repo: &impl Admissions, p: &Principal, plan: &Admission) -> Result<()> {
    if plan.subject != p.subject {
        return Err(Error::Forbidden);
    }
    repo.release_creation(plan)
}

pub fn provision(
    repo: &impl edaya_school::ports::onboarding::Setup,
    school: &SchoolId,
    context: edaya_school::services::onboarding::SetupContext<'_>,
    digest: &str,
    command: Command,
) -> Result<Created> {
    if &context.plan.school != school || context.plan.digest != digest {
        return Err(Error::Forbidden);
    }
    edaya_school::services::onboarding::execute(repo, context, command)
}

pub mod catalog;

pub fn project_completion(
    repo: &impl Admissions,
    principal: &Principal,
    school: &SchoolId,
) -> Result<()> {
    repo.project_completed(school, &principal.subject)
}

/// An actor selection can participate in school creation only in staff scope.
pub fn selected_school(kind: Option<&str>, school: Option<String>) -> Option<String> {
    school.filter(|_| kind == Some("staff"))
}
