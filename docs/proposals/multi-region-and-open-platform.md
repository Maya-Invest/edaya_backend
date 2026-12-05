# EDaya multi-region architecture and open platform

**Target architecture and migration proposal · 5 December 2026**

## Executive summary

Move from one API per environment to a global control plane and regional school APIs. Make EDaya an open platform through delegated OAuth access and signed webhooks. Start with Côte d’Ivoire, repeat the deployment for Anglophone West Africa, then expand to North America. Support international programs across deployments.

EDaya already separates Account and School storage. The first migration separates their **runtime and operational ownership** while preserving Account IDs, school IDs, profile permissions and academic history. The platform migration gives Spark and other partners a common integration contract while preserving access controls during the transition.

The regions and rollout order below are planning targets. The checkout does not establish pilot launch status, approved hosting locations or production capacity limits.

## What the project already provides

The baseline is the local checkout of `edaya_backend` (`857a9f0a`), `edaya_frontend` (`740f1c3a`) and `edaya_mobile` (`6829f11`), including uncommitted work. Deployment configuration describes intended environments. Live services, database migrations and Spark itself were outside this review.

| Area | Repository evidence and implications |
| --- | --- |
| Applications | Three repositories. The [backend monorepo](../../README.md) uses `apps/api`, `package/*` and `tooling/*`. The SvelteKit frontend has a staff/school webapp and platform webadmin. Flutter/Levit release targets are guardian and teacher. Keep the control and regional Workers together in the backend monorepo. |
| Runtime | One Hono/Zod OpenAPI Worker per configured environment exposes Account and School operations. Separate PostgreSQL databases use Drizzle adapters and separate Hyperdrive bindings. The documented production origin is `https://api.edayaplus.com`. [Identity boundary](../reference/central-identity.md) · [Wrangler configuration](../../apps/api/wrangler.jsonc) |
| Human identity | Better Auth sits behind EDaya’s Account contracts. Browser sessions use host-only HttpOnly cookies. Native clients use an opaque renewal credential. School requests use a five-minute ES256 access token. The API origin is the issuer and ordinary audience. Teacher-code tokens use the restricted `/teacher` audience and school/teacher scope. Public keys are at `/.well-known/jwks.json`. [Claims](../../apps/api/src/identity/server/claims.ts) · [Issuance](../../apps/api/src/identity/account-auth.ts) · [Verification](../../apps/api/src/identity/server/verify.ts) |
| Authorization | The selected actor, action and resource determine access. Staff use current grants and assignments. Teacher, guardian and student access follows current relationships. A guardian profile cannot inherit a staff grant. Platform operators, staff service accounts and per-school machine clients have distinct authority. [Authorization model](../../package/domain-authorization/src/README.md) |
| Background work | The [Worker](../../apps/api/src/entries/worker.ts) already exports `fetch`, `scheduled` and `queue`. The [scheduler](../reference/job-scheduler.md) uses D1 on Workers, SQLite in local Bun, and versioned references on `CRON_JOBS`. [Document rendering](../architecture/document-renderer.md) and [messaging](../architecture/notification-router.md) use in-process adapters. R2 stores private files. Channel availability depends on configuration. |

**Work in progress matters to the design.** The local [identity composition](../../apps/api/src/identity/composition.ts) also checks the live Account session and continuing teacher-code eligibility. The [platform administration changes](./client-alignment.md#platform-admin-entry-point) add School-side administration, audit, usage and machine action scopes, plus Account-side session revocation and audit projection. Verify the release baseline before planning a cutover.

## Target ownership

| Plane | Responsibilities | Authoritative data and infrastructure |
| --- | --- | --- |
| Global control plane | Account login, MFA, sessions, revocation, signing keys, school discovery, platform administration, partner registration and OAuth grants. Add EDaya subscription billing here. | Control Worker, Account storage and global platform records in PostgreSQL, school-to-deployment registry, minimal Account-to-school discovery index, global scheduler and queues. |
| Regional school APIs | School profiles, grants and relationships, enrollment, teaching, assessment, attendance, reports, school fees, messaging, private files and partner data access. | One School Worker deployment per region, isolated School PostgreSQL and Hyperdrive binding, R2 bucket, D1 scheduler, queues, webhook subscriptions and delivery records. |

Move platform operator grants, global settings and platform audit ownership out of the School store. Keep school permissions, support consent, machine keys, school-specific policy and detailed delivery records regional. Global administration sends authorized commands to the owning region and receives receipts and minimal audit or usage summaries. Preserve masked, audited operator reads and the owner's support path during suspension. Future subscription billing is distinct from existing school fees.

The proposed hostnames are `auth.edaya.app` and `api-<region>.edaya.app`. They are examples pending DNS, certificate and origin validation. Keep the current origin available during client migration.

### Sign-in and school selection

1. Web and mobile authenticate with the control plane. Keep browser cookies and native renewal credentials on the authentication origin. Platform administrators use a separate platform audience.
2. Discovery returns the school ID, display label, deployment ID and approved API origin. Regions publish versioned link updates after commit and reconcile missed updates. The global index carries no school grants. A stale entry cannot authorize access.
3. On school selection, obtain a five-minute ES256 token for the regional audience. Preserve the Account subject, session ID, authentication assurance and restricted teacher-code scope. Reserve a distinct teacher audience on each regional origin. Clients validate the destination against trusted configuration, then bind the school transport to that origin. Switching schools replaces the token and isolates profile caches and offline work.
4. The region checks issuer, audience, expiry and signing key against the control plane’s published JWKS. For the first release, use a private control-plane call to check session status on each authenticated human request. Deny access if status cannot be verified. This preserves revocation behavior and makes control-plane availability a dependency.
5. Resolve the selected profile locally. Recheck school status, teacher-code eligibility and current grants or relationships. Filter reads before counts and pagination. Authorize writes inside the regional transaction. Reject requests for a school owned by another deployment.

### Service boundaries and infrastructure

Add `apps/control-plane` and a reusable regional Worker entry point beside `apps/api`. Reuse `package/domain-account`, `domain-authorization`, `domain-service`, `domain-core` and the existing adapters. Keep [ports with their consumers](../../AGENTS.md#architecture). Implement cross-plane calls through Cloudflare service bindings with named RPC entry points, explicit caller permissions and contract tests for Worker, Bun and in-memory adapters.

For school creation, reserve the school ID and destination globally, provision the school and initial owner regionally, then acknowledge activation. Use request IDs, durable receipts and retries. Reconcile incomplete operations. Each plane writes its own store. Cross-plane SQL joins and distributed transactions are outside the design.

Introduce Terragrunt stacks for global resources and regional instances of a reusable Terraform module. Use the existing Wrangler configuration as the inventory. Assign each resource to one deployment tool, import existing resources before transferring ownership, and verify that migration plans preserve stores, secrets and bindings.

## Academic policy belongs to the school

Keep hosting location, language and curriculum independent. Two schools in the same deployment may follow different programs. A school may change policy between academic years while its published reports must remain reproducible.

- Preserve [class placement and subject participation](../reference/unified-subject-enrollment.md). Compulsory subjects are automatic. Optional selections can cover the year or selected periods. Withdrawal must retain linked academic work and frozen rosters. Introduce independently scheduled course sections only for a demonstrated timetable or credit requirement.
- Start with [grade-level/year policy snapshots](../../package/domain-core/src/domain/school/grading-policy.ts), numeric entries with their original maximum, scale revisions, rounding, weighted report sections and rankings. Test a school's actual coefficients and expected reports using [existing configuration](../reference/school-grading-configuration.md).
- Preserve [submission, corrections and publication locks](../reference/marks-approval-and-release.md). A published report identifies the exact source marks and revisions. A generic JSON summary cannot replace those records. Expose existing calculations through a consumer-owned `GradingEngine` port. Select the implementation by versioned school/program policy, and test historical reports before adopting a new calculation.

Treat promotion thresholds, exam weights, letter bands, GPA, credits, ranking and IB rubrics as questions for the relevant school and program. A numeric scale alone cannot represent a rubric or a graduation decision. Require worked examples for transfers, exemptions, missing marks and repeat years. Keep relational constraints for enrollment and provenance. Use validated, versioned JSON only for a specific extension that warrants it.

| Planned profile | Build on existing behavior | Validate with participating schools |
| --- | --- | --- |
| Francophone West Africa, starting in Côte d’Ivoire | Class placement, numeric scales, coefficients and report rankings | 0–20 examples, rounding, ranks and promotion decisions |
| Anglophone West Africa | Optional subjects, weighted results and grade bands | Continuous assessment and exam weights, applicable A1–F9 mappings and progression |
| North American K–12 | Academic years, subjects, marks and report history | Individual course sections, credit accumulation, GPA and transcript rules by jurisdiction |
| International programs, including IB | Versioned policies and report definitions | Program-specific criteria, narratives, multiple tracks and bilingual transcripts |

## Background work and data location

Give each plane its own scheduler and queues. Move Account maintenance to the control plane and retain School jobs in each region. Reuse the existing Worker handlers, post-commit signals, leases, revision checks and opaque job references. Assign a single scheduler owner to each job during cutover.

Add separate regional notification, document and webhook queues with bounded retries, dead-letter handling and audited replay. Use stable job IDs, check the current revision before side effects and reconcile ambiguous provider responses. Keep existing rendering and delivery adapters. Measure queue age, report latency, notification delay and database saturation to decide when to extract dedicated job Workers.

**Location and privacy require separate evidence.** Document the country, institution, contracts, permitted processing and transfers. Verify provider guarantees for Neon, Hyperdrive, Workers, D1, queues, R2, backups, logs, support access, messaging and partner systems. Include global Account data and school links. A regional name gives no placement guarantee. [Cloudflare distinguishes R2 location hints from jurisdiction restrictions](https://developers.cloudflare.com/r2/reference/data-location/). [Canadian privacy guidance](https://www.priv.gc.ca/en/privacy-topics/airports-and-borders/gl_dab_090127/) allows cross-border processing under PIPEDA subject to accountability. [US Department of Education guidance](https://studentprivacy.ed.gov/sites/default/files/resource_document/file/FAQ_Cloud_Computing_0.pdf) addresses FERPA safeguards for cloud use. Obtain jurisdiction-specific review before making any compliance commitment.

## Open platform and Spark migration

### Partner contract

The control plane will provide OAuth 2.1 authorization and client registration. Evaluate `@better-auth/oauth-provider` behind EDaya’s Account contracts. Verify compatibility with session handling, signing keys, token audiences and revocation before adopting it.

Use authorization code with PKCE, registered redirect URIs and explicit grants. Bind delegated access to the client, subject, school, selected profile and regional audience. Map public scopes such as `grades:read` to existing actions. Regional APIs must verify the active grant and client, then enforce current record-level access, release policy and applicable consent. A guardian with that scope can see only released records for a currently linked child. Keep machine credentials separate for approved unattended operations.

Publish versioned domain events from a regional transactional outbox after the relevant change commits. For example, emit `score.published` only when a result becomes visible to the intended recipient. Send minimal references so partners retrieve records through the authorized API. Validate webhook destinations, block private-network targets, sign the timestamp and body with HMAC-SHA256, rotate secrets and use stable event IDs for deduplication. Recheck subscription and grant eligibility before delivery or replay.

### Transition from the existing Spark integration

**Existing integration.** School onboarding [provisions a Spark read client](../../package/domain-authorization/src/s2s/edaya-spark-onboarding.ts). Machine requests use a per-school `s2s_live_` key. A separate [shared-secret guardian lookup](../../apps/api/src/routes/edaya-spark-internal.routes.ts) returns linked schools and children. This is explicit Spark coupling. Never forward a human session token as a machine credential.

**First priority.** The local [access policy](../../package/domain-authorization/src/access/access-policies.ts) intersects active client, school, access class and action scope. The [legacy read set](../../package/domain-core/src/domain/platform/s2s-legacy-scopes.ts) includes payments and student notes. Inventory Spark’s actual calls and narrow its permissions. A school-wide read key cannot establish which child a particular guardian may see.

Keep managed Spark credential changes and policy edits blocked until the missing Spark checkout is available and the [qualification requirements](./client-alignment.md#platform-admin-entry-point) pass. Verify vault handoff, capability checks, suspension and reactivation across requests, sessions, caches and jobs. Include loss of a guardian link and policy-service failure. Preserve existing onboarding until a replacement is qualified.

Register Spark as the first delegated client. Move user-facing reads and guardian discovery to generic, grant-bound regional APIs. Migrate unattended calls to explicit school-approved machine scopes. Compare authorized results, test revocation and reconcile active credentials before retiring the shared-secret resolver and Spark-specific provisioning. The missing Spark repository blocks its cutover. The platform can be qualified independently with a reference client.

## Implementation roadmap

### 1. Global control plane and Côte d’Ivoire pilot

- Confirm the deployed versions of Account, School and platform administration. Inventory profile discovery, privileged MFA, invitations, locale synchronization and support flows that currently cross the boundary in process.
- Extract the control Worker and deploy the first regional API (`wa-fr`). Backfill the routing index and migrate global platform records while retaining school IDs, academic history, file references and regional grants. Wrap existing grading calculations in the first policy adapter. Separate scheduler ownership and provision the first regional stack.
- Update webapp, webadmin and both mobile apps for discovery and audience-specific tokens. Record contract changes in [client alignment](./client-alignment.md), regenerate TypeScript and Dart clients and test them together. During a time-limited transition, let the old origin validate legacy credentials and forward authorized operations to the single owning deployment. Restrict legacy audiences to that entry point and publish a minimum client version and retirement date. Require fresh login when changing the authentication origin.

**Exit criteria.** Rehearse the cutover and rollback with synthetic data. Verify login, MFA, session revocation, school switching, offline drafts, suspension and owner support. Compare pilot grades, rankings, published reports and private files before and after migration. Reject wrong-region and wrong-profile access.

### 2. Anglophone West Africa and open platform

- Instantiate `wa-en` from the same regional module and Worker code. Add school-approved grading and enrollment policies. Exercise a multi-school Account across both deployments.
- Release partner registration, delegated scopes, grant revocation and signed regional webhooks. Qualify Spark against the new contracts and retain its existing path until its migration checks pass.

**Exit criteria.** Demonstrate repeatable deployment and regional workload isolation. With a reference client, test consent withdrawal, lost guardian links, disabled schools, draft visibility, duplicate events and delivery recovery. Require separate end-to-end evidence from Spark before switching its traffic.

### 3. North America, international programs and scale

- Provision deployments for approved US or Canadian locations. Use separate deployments wherever customer or jurisdiction requirements differ. Add section scheduling, credits, transcripts and international program extensions against agreed examples.
- Load-test end-of-term processing and extract heavy document consumers where needed. Exercise regional recovery and control-plane outages.

**Exit criteria.** Document location and transfer guarantees for each launch, including global identity and partner flows. Validate transcripts and historical reports with participating schools. Demonstrate restore, rollback and agreed performance under peak load.

### Cutover rule for every school move

Pause writes and job dispatch, drain or fence outstanding work, copy and reconcile school records and files, then switch the routing version and resume on one deployment. Account for issued file URLs and pending events. Before new writes, rollback can restore the old route. After new writes, stop traffic and reconcile changes before reverting. Never allow two deployments to accept writes for the same school.
