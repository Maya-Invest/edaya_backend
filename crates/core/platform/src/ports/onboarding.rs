use super::Administration;
use crate::domain::{
    ActorId, Instant, Result, SchoolId, SubjectId, Tenant,
    integrations::Client,
    onboarding::{
        Admission,
        claims::{Acceptance, Transfer},
        invitation::{Command, Invitation, Purpose, Receipt, Sealed},
    },
    support::Filter,
};
pub use edaya_kernel::onboarding::Vault;

pub trait Admissions: Administration {
    fn reservation(
        &self,
        invitation: Option<&str>,
        school: Option<&SchoolId>,
    ) -> Result<Option<Admission>>;
    fn reserve_creation(&self, plan: &Admission) -> Result<()>;
    fn release_creation(&self, plan: &Admission) -> Result<()>;
    fn publish_school(
        &self,
        plan: &Admission,
        tenant: &Tenant,
        spark: &Client,
        hash: &str,
    ) -> Result<()>;
    fn project_completed(&self, school: &SchoolId, subject: &SubjectId) -> Result<()>;
}

pub struct Caller {
    pub actor: ActorId,
    pub subject: SubjectId,
    pub school: Option<SchoolId>,
    pub kind: Purpose,
}

pub struct Queued {
    pub key: String,
    pub row: Invitation,
    pub envelope: String,
    pub kind: Purpose,
}

pub trait InvitationStore {
    fn invitation_id(&self) -> String;
    fn invitations(&self, caller: &Caller, q: &Filter) -> Result<Vec<Invitation>>;
    fn invitation(&self, id: &str, kind: Purpose) -> Result<Option<Invitation>>;
    fn replay_invitation(&self, caller: &Caller, input: &Command) -> Result<Option<Invitation>>;
    fn write_invitation(
        &self,
        caller: &Caller,
        input: &Command,
        row: &Invitation,
        sealed: Option<Sealed>,
        now: Instant,
    ) -> Result<()>;
    fn pending(&self, creation: bool, now: Instant, key: Option<&str>) -> Result<Option<Queued>>;
    fn claim(&self, key: &str, row: &Invitation) -> Result<()>;
    fn claimed(&self, receipt: &Receipt) -> Result<Option<Invitation>>;
    fn complete(&self, receipt: &Receipt, row: &Invitation) -> Result<()>;
}

pub trait Claims {
    fn by_digest(&self, digest: &str) -> Result<Option<Invitation>>;
    fn accepted(&self, command: &Acceptance) -> Result<bool>;
    fn outstanding(&self, school: Option<&SchoolId>) -> Result<Option<Transfer>>;
    fn reserve(&self, transfer: &Transfer) -> Result<()>;
    fn cancel(&self, transfer: &Transfer) -> Result<()>;
    fn record(&self, command: &Acceptance, row: &Invitation, now: Instant) -> Result<()>;
}
