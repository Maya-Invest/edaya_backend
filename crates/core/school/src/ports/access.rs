//! Permissions, membership, school sessions and teacher access codes.
use crate::{
    domain::{
        access::{Binding, Defaults, Manual, Resolved, Role, State},
        *,
    },
    ports::people::{Registry, StaffReads},
};

pub type Member<'a> = Option<(&'a ActorId, &'a YearId)>;

pub trait Access: Registry {
    fn roles(&self) -> Result<Vec<Role>>;
    fn role_bindings(&self, key: Member<'_>) -> Result<Vec<Binding>>;
    fn manuals(&self, key: Member<'_>) -> Result<Vec<Manual>>;
    fn scope_defaults(&self, key: Member<'_>) -> Result<Vec<Defaults>>;
    fn resolved(&self, key: Member<'_>) -> Result<Vec<Resolved>>;
    fn save_role(&self, row: &Role) -> Result<()>;
    fn delete_role(&self, id: &str) -> Result<()>;
    fn save_state(
        &self,
        staff: &ActorId,
        year: &YearId,
        before: &State,
        after: &State,
    ) -> Result<()>;
}

pub trait Profiles: StaffReads {
    fn guardian(&self, id: &ActorId) -> Result<crate::domain::people::family::Guardian>;
    fn linked(&self, id: &ActorId) -> Result<Vec<StudentId>>;
    fn profiles(&self, subject: &SubjectId) -> Result<Vec<Profile>>;
    fn has_year(&self, year: &YearId) -> Result<bool>;
}

pub use edaya_kernel::Directory;

/// Resolve a possible directory membership against the school's live records.
pub trait AccountLinks {
    fn linked_account(&self, id: &SubjectId) -> Result<bool>;
}
