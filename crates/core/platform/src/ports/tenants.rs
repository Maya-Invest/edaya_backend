use crate::domain::{DirectoryQuery, Organization, OrganizationQuery, Result, SchoolId, Tenant};
pub use edaya_kernel::Directory;

pub trait Tenants {
    fn tenant(&self, id: &SchoolId) -> Result<Option<Tenant>>;
    fn organization(&self, id: &str) -> Result<Option<Organization>>;
    fn has_schools(&self, id: &str) -> Result<bool>;
    fn directory(&self, q: &DirectoryQuery) -> Result<(Vec<Tenant>, u64)>;
    fn organizations(&self, q: &OrganizationQuery) -> Result<Vec<Organization>>;
}
