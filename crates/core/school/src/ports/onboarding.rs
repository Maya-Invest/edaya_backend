//! School setup, invitations, ownership transfers and account linking.
use crate::{
    domain::{
        ActorId, Instant, Result, SubjectId,
        academics::catalog::{AcademicYear, Period, School, StaffMember},
        notifications::messaging::Language,
        onboarding::{
            Admission, Preset, Provisioned, Sealed,
            claims::{Decision, Transfer},
            curriculum::Structure,
            link::Invite,
        },
        *,
    },
    ports::{access::Profiles, people::StaffWrites},
};

pub use edaya_kernel::onboarding::Vault;

pub trait Setup: Profiles + StaffWrites {
    fn initialized(&self) -> Result<Option<School>>;
    fn create(
        &self,
        school: &School,
        owner: &StaffMember,
        profile: &Profile,
        plan: &Admission,
    ) -> Result<()>;
    fn original_admission(&self) -> Result<Option<String>>;
    fn receipt(&self, plan: &Admission, request: &str) -> Result<Option<Provisioned>>;
    fn record(&self, plan: &Admission, request: &str, result: &Provisioned) -> Result<()>;
    fn save_calendar(&self, year: &AcademicYear, periods: &[Period]) -> Result<()>;
    fn install(&self, structure: &Structure) -> Result<()>;
    fn apply_preset(&self, staff: &StaffMember, year: &YearId, preset: &Preset) -> Result<()>;
}

pub trait Ownership: StaffWrites {
    fn ownership_receipt(&self, plan: &Transfer) -> Result<Option<Decision>>;
    fn store_receipt(&self, plan: &Transfer, result: Decision) -> Result<()>;
    fn save_owner(&self, school: &School, member: &StaffMember) -> Result<()>;
    fn actor_id(&self) -> Result<ActorId>;
}

pub trait Local {
    fn invite(&self, id: &str) -> Result<Option<Invite>>;
    fn latest(&self, kind: Kind, target: &ActorId) -> Result<Option<Invite>>;
    fn invitation_catalog(&self) -> Result<communications::Settings>;
    fn invitation_language(&self, id: &str) -> Result<Language>;
    fn create_invite(
        &self,
        row: &Invite,
        token: Sealed,
        contact: &str,
        language: communications::Locale,
    ) -> Result<()>;
    fn update_invite(&self, row: &Invite) -> Result<()>;
    fn subject_bound(&self, kind: Kind, subject: &SubjectId, id: &ActorId) -> Result<bool>;
    fn link_profile(&self, p: &Profile, owner: bool) -> Result<()>;
    fn queue_membership(&self, subject: &SubjectId) -> Result<()>;
    fn envelope(&self, id: &str) -> Result<Option<String>>;
    fn pending_guardians(&self, now: Instant) -> Result<Vec<Invite>>;
    fn elevated(&self, staff: &ActorId, now: Instant) -> Result<bool>;
}
