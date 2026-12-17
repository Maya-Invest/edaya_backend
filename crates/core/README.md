# EDaya core

Choose the core that owns the decision. The three crates are peers. None depends on another. The [application layer](../application) coordinates workflows that cross their transaction boundaries. A [Worker adapter](../../apps/cloudflare/src/runtime.rs) implements ports for Cloudflare.

| Core | Domain | Ports | Services |
| --- | --- | --- | --- |
| [Identity](identity) | [Credentials and sessions](identity/src/domain/mod.rs) | [Account storage](identity/src/ports/mod.rs) | [Sign-in, verification and revocation](identity/src/services/mod.rs) |
| [Platform](platform) | [Tenants, policy and operator authority](platform/src/domain/mod.rs) | [Administrative storage and gateways](platform/src/ports/mod.rs) | [Cross-school workflows](platform/src/services/mod.rs) |
| [School](school) | [School entities, rules and authority](school/src/domain/mod.rs) | [School storage and gateways](school/src/ports/mod.rs) | [Operations within one school](school/src/services/mod.rs) |

School and Platform both use [`edaya-kernel`](../kernel/src) for identifiers, error and time representations, and contracts such as the [effective policy](../kernel/src/policy.rs), [delivery records](../kernel/src/delivery) and [ownership decisions](../kernel/src/onboarding/claims.rs). Identity keeps its own account and authentication types. Add a type to the kernel only when both sides need the same representation or behavior.

Services call domain rules and use ports for effects. Ports can reference domain types. Domain code operates on supplied data and time. Implement storage in [SQLite](../adapters/sqlite/src) and keep HTTP parsing in [the HTTP adapter](../adapters/http/src). The [layer test](../../testing/backend/tests/core_layers.rs) checks the direction of imports.

## Platform groups

| Group | Domain | Ports | Services |
| --- | --- | --- | --- |
| `operators` | [Accounts and delegation](platform/src/domain/operators) | [Operators and account ledger](platform/src/ports/operators.rs) | [Operator and account workflows](platform/src/services/operators.rs) |
| `tenants` | [Schools and organizations](platform/src/domain/tenants.rs) | [Tenant directory](platform/src/ports/tenants.rs) | [Search and school listings](platform/src/services/tenants.rs) |
| `policies` | [System settings and commands](platform/src/domain/policies.rs) | [Settings and preferences](platform/src/ports/policies.rs) | [Policy changes and capabilities](platform/src/services/policies.rs) |
| `onboarding` | [Admissions and invitations](platform/src/domain/onboarding) | [Reservations and claims](platform/src/ports/onboarding.rs) | [Admission, publication and ownership](platform/src/services/onboarding) |
| `integrations` | [Clients and scopes](platform/src/domain/integrations.rs) | [Clients and credentials](platform/src/ports/integrations.rs) | [Credential management](platform/src/services/integrations.rs) |
| `support` | [Cases and grants](platform/src/domain/support.rs) | [Cases](platform/src/ports/support.rs) | [Support access and case management](platform/src/services/support.rs) |
| `monitoring` | [Metrics and diagnostics](platform/src/domain/monitoring.rs) | [Activity and audit](platform/src/ports/monitoring.rs) | [Reports and delivery inspection](platform/src/services/monitoring.rs) |
| `projections` | [School change messages](platform/src/domain/projections.rs) | [Watermarks and work queues](platform/src/ports/projections.rs) | [Ordered change ingestion](platform/src/services/projections.rs) |

### Following a school registration

1. [Platform](platform/src/services/onboarding/admission.rs) checks the creation invitation and reserves the school for the applicant.
2. [School](school/src/services/onboarding/setup.rs) creates its records, configures the curriculum and saves a receipt in its own transaction.
3. The [HTTP adapter](../adapters/http/src/handlers/onboarding/setup.rs) sends the committed school summary to Platform for publication. The [Worker](../../apps/cloudflare/src/runtime/onboarding.rs) coordinates these calls. [Recovery tests](../../testing/backend/tests/sqlite/membership.rs) cover interruptions between commits.

## School groups

Look up the same group under `domain/`, `ports/` and `services/`. The domain and services directories each have a `mod.rs` that exposes their public API. Each port file holds the group's distinct traits and the types exchanged with adapters. The school retains [manager verification](school/src/services/access/support.rs) and [local job recovery](school/src/services/read_models/projections.rs) because they require current school records.

| Group | Domain | Ports | Services |
| --- | --- | --- | --- |
| `access` | [Membership, authorization and grants](school/src/domain/access) | [Traits](school/src/ports/access.rs) | [School sessions, profiles, assignments and teacher access codes](school/src/services/access) |
| `onboarding` | [School setup, local invitations and ownership](school/src/domain/onboarding) | [Traits](school/src/ports/onboarding.rs) | [Provisioning, ownership application and account linking](school/src/services/onboarding) |
| `people` | [Students, guardians, staff and annual records](school/src/domain/people) | [Traits](school/src/ports/people.rs) | [Registration, family links and staff management](school/src/services/people) |
| `enrollment` | [Placement, promotion and subject choices](school/src/domain/enrollment) | [Traits](school/src/ports/enrollment.rs) | [Enrollments, transfers, rosters and participation](school/src/services/enrollment) |
| `academics` | [Academic years, grades, classes and curriculum](school/src/domain/academics) | [Traits](school/src/ports/academics.rs) | [Academic calendars, programs and teaching assignments](school/src/services/academics) |
| `timetable` | [Lesson calendars, workload and scheduling constraints](school/src/domain/timetable) | [Traits](school/src/ports/timetable.rs) | [Resource allocation and timetable generation](school/src/services/timetable) |
| `school_life` | [Attendance, justifications, incidents, logbooks and health](school/src/domain/school_life) | [Traits](school/src/ports/school_life.rs) | [Attendance sheets, discipline, lesson entries and student notes](school/src/services/school_life) |
| `corrections` | [Revision rules and approval states](school/src/domain/corrections) | [Traits](school/src/ports/corrections.rs) | [Review and correct attendance, incidents, logbooks and report comments](school/src/services/corrections) |
| `assessments` | [Sheets, marks, calculations and grading policies](school/src/domain/assessments) | [Traits](school/src/ports/assessments.rs) | [Enter, submit and review marks or request a change](school/src/services/assessments) |
| `reporting` | [Result histories, rankings and report cards](school/src/domain/reporting) | [Traits](school/src/ports/reporting.rs) | [Calculate, comment on and publish reports](school/src/services/reporting) |
| `communications` | [Announcements, conversations and channel settings](school/src/domain/communications) | [Traits](school/src/ports/communications.rs) | [Draft announcements, select recipients and manage threads](school/src/services/communications) |
| `notifications` | [Device preferences, dispatch and delivery states](school/src/domain/notifications) | [Traits](school/src/ports/notifications.rs) | [Create notices, dispatch messages and read the inbox](school/src/services/notifications) |
| `feedback` | [Survey templates, audiences and confidentiality](school/src/domain/feedback) | [Traits](school/src/ports/feedback.rs) | [Run campaigns, collect responses and moderate comments](school/src/services/feedback) |
| `finance` | [Subscriptions, charges, payments and ledger entries](school/src/domain/finance) | [Traits](school/src/ports/finance.rs) | [Bill, collect, allocate and reverse payments](school/src/services/finance) |
| `documents` | [Templates, issuance, attachment and photo rules](school/src/domain/documents) | [Traits](school/src/ports/documents.rs) | [Prepare, issue and retrieve documents and files](school/src/services/documents) |
| `imports` | [Batch, template and cell validation rules](school/src/domain/imports) | [Traits](school/src/ports/imports.rs) | [Preview, resolve references, execute batches and export results](school/src/services/imports) |
| `read_models` | [Dashboard, home and directory data](school/src/domain/read_models) | [Traits](school/src/ports/read_models.rs) | [Read scoped records, profiles, directories and summaries](school/src/services/read_models) |

## Following an enrollment

1. [Placement](school/src/services/enrollment/placement.rs) loads the student and class through [the enrollment ports](school/src/ports/enrollment.rs) and checks the caller's [authority](school/src/domain/access/authorization).
2. The [class and student rules](school/src/domain/people/students.rs) check capacity and active status. [Enrollment](school/src/domain/enrollment/placement.rs) defines the valid transitions and dates.
3. [Participation](school/src/services/enrollment/participation/placement.rs) saves the enrollment and subject choices through the same store. [The enrollment command](school/src/services/enrollment/mod.rs) records student billing work and materializes notifications before returning. All writes share one transaction and roll back together. Bulk imports compose the internal placement primitives under their own billing policy.

## Adding a use case

Choose the group that owns the decision. Keep a small workflow in one service module. Split larger workflows by responsibility as in [assessment commands and queries](school/src/services/assessments/mod.rs) and [import preview](school/src/services/imports/preview/mod.rs). Add each interface to the group's existing port file. Check school permissions in [School authorization](school/src/domain/access/authorization) and operator permissions in [Platform authorization](platform/src/domain/operators/authorization.rs).

## Rust imports

Use the group name in Rust paths. For example, placement services and their storage traits now share the `enrollment` namespace.

```rust
use edaya_school::domain::access::authorization::Actor;
use edaya_school::domain::enrollment::Enrollment;
use edaya_school::ports::enrollment::Placements;
use edaya_school::services::enrollment::placement::enroll;
```

Import cross-school operations from `edaya_platform`. For example, the Worker reads a school's effective capabilities through the policy service, which needs only the tenant and policy ports.

```rust
use edaya_platform::domain::{Result, SchoolId, policies::Effective};
use edaya_platform::ports::{policies::Policies, tenants::Tenants};
use edaya_platform::services::policies::capabilities;

fn school_policy(store: &(impl Tenants + Policies), id: &SchoolId) -> Result<Effective> {
    capabilities(store, id)
}
```

The group names affect Rust callers only. The [HTTP contract](../../contracts/openapi.json) is unchanged.

## Local checks

Run from the repository root.

```sh
cargo test --locked -p edaya-school -p edaya-identity -p edaya-platform -p edaya-kernel
cargo test --locked -p edaya-tests --test core_layers
cargo xtask check
```
