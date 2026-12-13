//! Platform rules, operator authority and the messages exchanged with schools.
use chrono::NaiveDate;
use edaya_kernel::serialize_instant;
pub use edaya_kernel::{
    ActorId, Assurance, Error, Instant, Principal, Result, SchoolId, SubjectId,
};
use serde::{Deserialize, Serialize};

pub mod integrations;
pub mod monitoring;
pub mod onboarding;
pub mod operators;
pub mod policies;
pub mod projections;
pub mod support;
pub mod tenants;

pub use monitoring::{
    Activity, AuditFilter, Conversions, DeliveryCount, DirectoryQuery, Job, JobsFilter,
    OrganizationFilter, OrganizationQuery, Retry, Usage,
};
pub use operators::{FirstOperator, Operator, OperatorCommand, PlatformAccess};
pub use policies::{
    Change, Changed, Channel, Effective, Notifications, Settings, SettingsCommand, SystemSettings,
};
use tenants::bounded;
pub use tenants::{
    Organization, OrganizationCommand, OrganizationInfo, PreferenceChange, PreferenceView,
    Preferences, SchoolCommand, SchoolPolicy, Tenant,
};
