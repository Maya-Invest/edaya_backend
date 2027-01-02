# EDaya · Clean cutover to ten Durable Object classes

**Local candidate through W10.** The [compatibility baseline](../../contracts/cutover/README.md) records the three-object Worker. The candidate uses the ten private bindings below. The [implementation log](implementation.md) explains the running code, tests, remaining school-wide projections and qualification risks. The rest of this document is the design and release checklist. W11 and the hosted switch remain separate.

**Cutover strategy.** Keep the current HTTP contract and clients. Build the replacement in isolation, prove it with synthetic schools, then switch the existing hostname once. Start with empty production stores. Skip data conversion, dual writes, traffic mirroring and per-school migration flags. Preserve deployed environments until their owners retire them separately.

**First milestone** — log in, open a class roster, submit attendance, promote a student across two years and revoke the teacher’s access in the same session. Prove this path before distributing the remaining school features. It exercises the two hardest constraints, atomic placement and immediate access changes.

## 1. Scope and acceptance contract

The [W0 manifest](../../contracts/cutover/phase0.json) identifies the exact base revision, staged inputs and frozen comparisons. The [OpenAPI contract](../../contracts/openapi.json) is version `0.0.1`, SHA-256 `428f380c6191a93f0fa53c24f6bb64a735ac359cba4d5995fbf6bd63dd12cea4`.

| Planning artifact | How to use it |
| --- | --- |
| [Operation inventory](operations.csv) | All 786 method/path pairs on 780 paths, including 515 in the client inventory. Filter by work package or lead. Seven operations lack an `operationId`. Use method plus path template as the unique key. |
| [Storage inventory](storage.csv) | All 157 source table occurrences in the three SQLite bootstraps, including repeated tables from shared SQL. Source paths are relative to [the SQLite adapter](../../crates/adapters/sqlite/src). Each row names a proposed owner and the first package responsible for the table. |
| [Existing evidence](../../contracts/README.md) | 733 operations in 58 workflows and 53 reviewed separately. The review covers 46 with no inventoried client call, five with another consumer and two expected conflicts. Keep all of them. |

These are design assignments. A lead owns the main decision or coordinates a composite result. Every request still enters through the Worker. A lead can need multiple participants. Table locations alone cannot establish which operations share a transaction. The inventories exclude indexes, triggers, views, fields within JSON documents and staging-only fixtures. Review those separately before splitting each handler.

### What must stay identical

- Keep methods, paths, query parsing, allowed headers, optional fields, validation order, status and error codes, response shapes, ID formats, dates, nulls, redirects, binary responses, CORS, cookies, token semantics, issuer, audiences, JWKS URL and current signature verification rules.
- Preserve actor selection, support grants, service accounts, teacher scope, suspension exceptions and the distinction between forbidden, absent and invalid resources. Keep authorization on retries. Never trust object keys or actor identity supplied by the caller without validation.
- Preserve French ordering, stable tie-breaks, pagination, directory ETags and `If-None-Match`, idempotency scope, read-after-write behavior and atomic batches. Keep existing synchronous success responses. Do not add a polling flow, new header, year parameter, client-generated command ID or API version.
- Keep both direct class-subject deletion routes returning HTTP 409 with `CLASS_SUBJECT_MANAGED_BY_SUBJECT`. Keep public, internal, callback and signed-file routes under their existing access rules. Private object calls are unreachable from public routing.

## 2. Target ownership

Use ten SQLite-backed classes. Encode object names from a versioned, unambiguous tuple with separate namespaces per environment. Include school ID even for apparently global conversation and year IDs. Enforce the tuple again on the receiving side. Keep raw personal data, credentials and challenge codes out of names and logs.

| Class · proposed binding | Instance key | Authoritative state and responsibilities | Lead operations |
| --- | --- | --- | ---: |
| `Platform` · `PLATFORM` | One global | Operators, organizations, tenant policy, provisioning reservations, operator audit, support grants, administrative invitations, platform delivery and compact school summaries | 57 |
| `Account` · `ACCOUNTS` | Account ID | Security state, MFA, sessions, sign-out, user preferences and a derived list of candidate schools | 19 |
| `Identifier` · `IDENTIFIERS` | Kind and keyed digest of normalized identifier or opaque lookup handle | Unique contact claims, OTP lifecycle, verification attempts and short-lived routing records for opaque credentials | 9 |
| `School` · `SCHOOLS` | School ID | People and links, permissions, years and periods, classes and capacity, placements, subject participation, shared catalogs, school-wide incidents, shared resource reservations, import coordination, assets and document numbers | 374 |
| `SchoolYear` · `SCHOOL_YEARS` | School ID, academic year ID | Teaching assignments, scheduling, lessons, attendance, assessments, grading, reports, annual feedback and local access checks | 191 |
| `SchoolFinance` · `SCHOOL_FINANCE` | School ID | All years of billing, charges, payments, allocations, reversals and reconciliation. Year remains a ledger dimension | 64 |
| `SchoolNotifications` · `SCHOOL_NOTIFICATIONS` | School ID | Announcements, audiences, school inbox, templates, devices, dispatch attempts and a derived thread index | 44 |
| `SchoolAnalytics` · `SCHOOL_ANALYTICS` | School ID | Rebuildable summaries and cross-year history indexes. Authoritative corrections go to the originating owner | 3 |
| `Conversation` · `CONVERSATIONS` | School ID, conversation ID | One thread, participants, ordered notes, resolution and read positions | 6 |
| `DeliveryLimiter` · `DELIVERY_LIMITERS` | Provider account and actual quota scope | Atomic slot reservations and retry timing across all senders sharing that quota | 0 |

The remaining 19 operations are Worker-led, including discovery of public configuration, callbacks and composed reads. The limiter is internal. Counts measure API surface, not throughput. A school with 50 academic years can have 50 year objects but still has one placement authority and one ledger. Instantiate years on demand. A single busy current year remains the main academic capacity test.

### Deliberate boundaries

**Keep placement in School.** The existing [placement service](../../crates/core/school/src/services/enrollment/placement.rs) closes an old enrollment and opens a new one while protecting capacity and the single active seat. Keep that transaction, including applicable subject participation, progression, the receipt and downstream change records. The two year objects receive effective-dated views. This also covers transfers within a school. Keep the existing transfer scope and rejection rules.

**Keep calendar edits atomic.** The [academic calendar service](../../crates/core/school/src/services/academics/academic.rs) rewrites participation windows when year or period dates change. Store years, academic periods and period definitions in School. Commit date edits and reconciled participation together and publish a single revision to the affected years. A failure halfway through a date edit must roll back every selection. Preserve `ACADEMIC_PERIOD_HAS_DEPENDENCIES` on attempts to move a referenced period. This keeps two year references local and moves the report-card reference across the boundary. SchoolYear must retain a versioned local period row for report cards and register its use with School.

**Separate annual work from shared definitions.** School owns the published-year uniqueness rule, class identity, grade scales, subjects, offered class subjects and school-wide resource reservations. SchoolYear owns annual execution, teacher assignments and progress. The school calendar coordinates conflicting teacher bookings across years. School retains staff grants scoped to a class, offering, assessment or lesson. A yearless incident stays with School even when it references a lesson. School owns feedback templates and the year owns campaigns using pinned template revisions.

**Keep a complete financial transaction in one place.** Late payments and corrections to past years continue on the same ledger. The [current enrollment adapter](../../crates/adapters/http/src/handlers/enrollment/placement.rs) calls `student_changed`. Trace its exact effects before extraction. Persist the billing trigger with placement, deduplicate at Finance and preserve synchronous visibility wherever currently observed.

**Make the storage split explicit.** The inventory finds 52 distinct child-table/parent-table pairs across proposed owners on 32 child tables. For each `cross_owner_parents` entry, document insert, update, delete, history and failure behavior. Use local foreign keys to versioned reference rows for replicated data. Where deleting a referenced resource must be blocked, reserve the reference at its owner before committing the dependent row, release after deletion and reconcile interrupted reservations. Never silently drop a constraint. Review JSON references and uniqueness across years separately.

Audit reads used as write guards. For example, the [calendar repository](../../crates/adapters/sqlite/src/school/academics/calendar.rs) checks dashboard tables before allowing deletion. Replace those checks with owner-maintained reference records. An Analytics rebuild or outage must never make a referenced period deletable. Race a delete against the first new assessment in that period and verify only a valid outcome can commit.

Rebuild `participation_windows` from local participation history. Replace the cross-owner joins in `enrolled_families` and `teaching_relationships` with current eligibility projections. Move the membership/language trigger behavior to Account events. Split `identity_rows` by kind. Install receipt, audit, change and cleanup tables only at producers that use them. Create dedicated target tables for routing, authorization, revisions and recovery. The CSV describes source coverage, not the final number of tables.

## 3. Dispatch behind the unchanged API

Keep parsing, verification and response mapping in [Worker routing](../../apps/cloudflare/src/runtime/routing.rs) and the [HTTP adapter](../../crates/adapters/http/src). Replace the school-wide [`SchoolStore` requirement](../../crates/adapters/http/src/context.rs) with per-handler capabilities. Keep the three domain crates and existing dependency rules. Network calls belong in the runtime or orchestration layer. Local services and SQLite transactions remain synchronous.

1. Match the current method and path, reject unsupported methods as today, parse the same body limits and establish the caller using the existing route-specific mechanism. Protected account paths verify the signed token in the Worker and check live session and security state in Account. Retain separate logic for signed files, API keys, anonymous auth, teacher tokens and platform operators.
2. Build a typed internal request with the trusted principal, original actor context, resource selector and operation. Add a private protocol version. Discard any incoming attempt to set internal metadata. Keep the Rust Worker’s private binding transport and typed request/response envelopes.
3. Resolve the destination using the handler’s existing semantics. Validate `X-School-Id`, `X-Actor-Id`, `X-Actor-Kind` and optional `X-Academic-Year-Id` exactly where applicable. Validate all supplied IDs against one another. Never let a supplied year override the actual resource owner. Platform routes retain their school-header restrictions.
4. The owner validates local policy, actor linkage, resource scope, effective dates and business rules. A warm year-scoped request should reach **Worker → Account → SchoolYear** without a School or Platform policy lookup. Route misses, cold activation, multi-domain commands and privileged operations can take additional calls.
5. Return the existing HTTP output only after all currently observable promises of that operation are met. Map internal failures through the existing error mapper. Do not leak storage topology, workflow states or internal identifiers.

### Resolving the school year

| Existing request | Internal behavior |
| --- | --- |
| `POST /core/queries/get-attendance-roster` with only `classGroupId` | Resolve class → year in a school-scoped directory. Cache a validated immutable mapping. On a miss consult School. The year checks actual class ownership and access. A stale route can trigger one authoritative re-resolution before executing. |
| An annual command containing only a lesson, assessment or campaign ID | Register a unique resource → year mapping at creation for IDs that cannot be resolved otherwise. Publish it before acknowledging creation. Keep tombstones or generations for deletion and reuse. Check ownership at the target, including on cache hits. |
| A teacher request using an implicit published year | Use the published year only when the existing handler permits it. Fence the old default during publication and validate the selected generation at the target. Resolve a missing or expired default through School. |
| `POST /core/commands/promote-student` | Accept the same enrollment, next enrollment, next class and effective date. School updates both years of placement in one transaction. Preserve the HTTP 200 `StudentClassEnrollment` response. |
| `GET /core/guardian/child-choices` and student histories | School resolves authorized children. Use an indexed, permission-filtered history read or bounded reads for the requested page. Preserve ordering across years. Never enumerate all year objects on a normal request. |

Use server-side caches only as routing hints. Prefer existing year selectors and class mappings over registering every new row. Inventory each resource-only route in W0. Keep resource-ID uniqueness where the current school database enforces it. Never infer the year from the current date or silently redirect a historical request into the active year.

### Identity without a shared Identity object

- Preserve opaque session and challenge formats. Route secrets without a visible account ID through a domain-separated keyed digest in Identifier. Store only a pointer, expiry and binding to the intended purpose there. Account remains authoritative for session validity. Remove or expire pointers on consumption, rotation and sign-out. These extra lookup instances and calls must be included in the simulator.
- Reserve a normalized identifier once, persist the pending link at Account, finalize the claim at Identifier and activate the link only against the committed generation. Recover interrupted link, unlink, registration and invitation workflows using the same operation identity. Preserve per-destination, per-account and source throttles. Keep OTP attempts and single use atomic at one owner.
- Provision one protected, versioned ES256 signing key set per environment. Preserve public JWKS, key rotation, browser and native behavior, MFA, privileged offboarding, tenant checks and separate teacher audience. Activate a teacher quick-login code only after delivery acceptance. Check current teacher eligibility at login and again at the resource owner. Never let a cached profile list grant access.

## 4. Synchronization and failure semantics

### Reliable local commits

Each owner commits its business mutation, scoped receipt where supported, audit and required outbox records in one [local SQLite transaction](https://developers.cloudflare.com/durable-objects/api/sqlite-storage-api/). Never hold that transaction over a network call. Recheck the caller on receipt replay and retain the existing conflict behavior for the same key with changed input. Generate durable IDs for internal steps. A payload hash alone cannot identify two distinct public actions.

Use a contiguous sequence per source, destination and stream, with source generation, schema version, event ID, payload and correlation ID. At the destination, apply changes and advance the cursor in one transaction. Ignore duplicates, reject old generations and pause a stream on gaps. Replay missing revisions or reinstall a consistent snapshot. The existing coalescing `school_changes` table cannot serve as this ordered log.

Attempt required deliveries directly after commit. Persist retryable work locally and use an alarm for recovery. Schedule the earliest durable deadline, re-arm after bounded batches and leave idle years asleep. Cover failure between persisting work and scheduling the alarm by arming a wake-up before committing pending work or using an equivalent tested atomic mechanism. [Cloudflare alarms](https://developers.cloudflare.com/durable-objects/api/alarms/) allow one alarm per instance and can retry delivery. Queue messages point to durable work. Handle [duplicate delivery](https://developers.cloudflare.com/queues/reference/delivery-guarantees/) and [out-of-order arrival](https://developers.cloudflare.com/queues/reference/how-queues-works/). Retain dead-letter records and reconcile unfinished work through private tooling.

### Local permissions with immediate revocation

Platform owns tenant restrictions. School owns school membership, staff permissions and profiles, guardian links, enrollment and default-year state. SchoolYear owns annual teaching assignments. Propagate only the fields needed by each consumer, including effective windows and source revisions. Use the same Rust authorization functions for native tests and deployed handlers.

| Step | Required behavior |
| --- | --- |
| Activate or rebuild | Register the consumer durably with the authority before serving. Snapshot at revision R, stage pages against a fixed revision, replay later changes, then atomically publish the view and cursor. Restart an inconsistent snapshot. Coordinate registration with pending restrictions so a new consumer cannot bypass one. |
| Normal request | Check the local serving generation, policy, current actor linkage, dates, roster and assignment in the operation’s transaction. A missing scope, expired serving lease, known gap or pending restriction requires refresh or denial. A healthy cursor alone cannot detect a lost final revocation. |
| Grant or add a student | Commit the grant at its authority. Apply the revision to active consumers needed for the next observable read before returning success. A delayed grant must never allow an early read. |
| Revoke, suspend, transfer, remove or change an effective window | Record a durable pending operation. Block new serving leases for the scope. Install a persistent deny fence on every affected serving consumer and collect acknowledgments **before** the authority commits the restriction. Each fence is serialized against local work. Commit the new state and release each fence only after the matching revision is installed. |
| Interrupted change | Before commit, resume or explicitly abort against the durable decision. After commit, retry publication until complete. Never clear a fence just because a timer expired. An unreachable active owner can delay the command. Preserve retry semantics and return only existing failure responses. |
| Archive or wake a year | Retire its serving registration only after it has stopped serving or enforced lease expiry with a conservative clock margin. A dormant year must refresh before serving again. Keep historical reads and late edits allowed by current rules. |

Use a hierarchy for suspension. Platform coordinates School, which coordinates active scoped consumers including SchoolYear, Finance, Notifications and Analytics. Preserve discovery and capability exceptions. A year assignment change also invalidates dependent recipient and permission views. Distinguish a revision that changes scope from a write of unrelated academic data. Sign-out and account disablement use the live Account check.

For conversation actions, route through a current participant check in SchoolNotifications. Bind the private authorization to one thread, actor, operation and generation. Track pending authorizations durably and drain or invalidate them before acknowledging a restriction. Conversation also checks its own participants and action rules. This bounds permission propagation without sending one revocation to every past thread. Measure the extra call during the messaging load test.

**Promotion example.** Fence the old and new affected rosters, including dependent guardian and teacher reads. Revalidate capacity and authority at School, then close the old seat and create the new placement and participation atomically. Deliver the resulting revisions to both active years and required dependents. If year two is unavailable after commit, the old scope stays protected, the operation is recoverable and retries reuse the original result. Test that no observer can use stale permissions or see two active seats.

### Guarantees for multi-owner work

Classify each route before moving it. Keep a durable in-progress record for multi-step operations. If a retry lacks a public idempotency key, reconcile using a stable business key only where the original operation defines one. Do not automatically retry an ambiguous non-idempotent write. Preserve existing asynchronous work as asynchronous. For strict read-after-write, require the necessary projection acknowledgments before success or serve from the owner. For a strict composite read, check a consistent revision set and retry a bounded number of times if the inputs change. A stale dashboard must never reveal records outside current access.

For an atomic batch spanning owners, first try to keep all authoritative changes together. If multiple owners are unavoidable, persist a coordinator decision at the existing scope owner, stage invisible updates at each participant, validate and lock the affected versions, then publish one commit or abort decision. Block affected readers until all participants have applied the decision. Recover in-flight batches by decision ID. Run crash tests at every transition. If an invariant cannot be preserved, change the placement of that operation before release. No partial public success is acceptable.

## 5. Implementation sequence

Build in small, testable changes on an isolated integration branch. Keep the current release available as an offline comparison target. Production receives only the completed stack. Counts below assign every operation to its first implementation package. W1 and W11 are shared work.

| Package | Prerequisites | Operations | Deliverable and exit test |
| --- | --- | ---: | --- |
| W0 · Contract and baseline | Current backend | 2 | Complete. The [manifest](../../contracts/cutover/phase0.json) pins the contract, edge and internal route probes, fixtures, negative cases and benchmark inputs. |
| W1 · Runtime and storage | W0 | 0 | Ten classes boot in isolated SQLite stores. Verify routing, private boundaries, durable retries, pause controls and one database per object key. |
| W2 · Identity | W1 | 30 | Account, Identifier, key management and the teacher-login interface. Race the same contact twice. Only one account can claim it. Finish real teacher eligibility checks in W3–W4. |
| W3 · Platform and School | W2 | 264 | Registration, provisioning, profiles, directory, policy, catalog and permission administration. Retry an interrupted school creation and ownership transfer. |
| W4 · First annual slice | W3 | 42 | Enrollment, subject participation, authorization, roster and attendance draft, submit and detail. Pass the two-year and revocation scenarios below. |
| W5 · Remaining academics | W4 | 257 | Period configuration, timetables, grading, reports, corrections, school life and feedback. Prove consistency through publication, archive and concurrent edits. |
| W6 · Finance | W4 | 64 | Ledger, auto-billing and financial reporting. Verify conservation of balances, corrections and replay across years. |
| W7 · Messaging and delivery | W3, then W4–W6 for event sources | 45 | Shared quota reservations, school and admin messaging, preferences and delivery recovery. Prove limits under simultaneous senders and retries. |
| W8 · Conversations | W4, W7 | 11 | Ordered thread writes, current participant checks, indexes and counters. Test concurrent replies, read markers, access removal and repair. |
| W9 · Analytics and composed reads | W5–W8 | 11 | Rebuild summaries and histories from source owners. Compare counts, profile pages, cross-year pagination and visibility for every actor. |
| W10 · Files, documents and imports | W3–W7 | 60 | Complete asset ownership, PDF and batch workflows. Verify signed access, interrupted uploads, partial import recovery and derived views in W9. |
| W11 · Qualification and launch | All above | 0 | Prove parity on native, Wasm, unmodified clients and hosted staging. Rehearse cutover and recovery before switching the public hostname. |

W5 and W6 can proceed independently once W4 passes. W7 can start with synthetic source events after W3. W9 and W10 must run together before qualification. Use fakes only in tests during development. No missing participant may return synthetic success in a release build.

### W0–W1 · Foundation changes

1. Add a route manifest and CI check alongside [the contract verifier](../../tooling/xtask/src/ci.rs). Compare the unique method/path set to the pinned contract and the implementation. Extend the worksheet during implementation with selector, authorization source, participants, receipt scope, required immediate effects, error mapping and scenario ID for each handler family. Fail on missing routes, duplicate matches or unresolved ownership.
2. Run existing fixtures against a pinned baseline binary. Add paired synthetic executions with identical clocks and IDs on the new runtime. Normalize only explicitly variable fields. Compare response headers and bodies, access decisions and committed effects. Keep the baseline test runner outside the production bundle. Explicitly record currently unavailable or rejected routes, including those absent from client inventories. A proposed lead does not authorize expanding access or implementing new behavior.
3. Add a typed key resolver, private request enum, version check, per-owner schema initializer and dispatch modules under [the Worker runtime](../../apps/cloudflare/src/runtime). Register all classes in [the runtime entrypoint](../../apps/cloudflare/src/runtime.rs) and [staging wrapper](../../apps/cloudflare/staging/index.js). Preserve the staging-only `DemoSeed` service binding. Avoid any production seed or debug endpoint.
4. Split [SQLite schema assembly](../../crates/adapters/sqlite/src/school/schema/mod.rs), repositories and fixture loaders by owner. Keep native and [Durable Object SQLite](../../crates/adapters/sqlite-do/src/lib.rs) execution aligned. Run real schema, index, trigger and query-plan tests against separate connections for every key. Fail any accidental cross-database SQL join.
5. Introduce reusable local outbox, inbox, stream cursor, command decision, alarm scheduler and barrier primitives. Inject crashes before and after each persistence point. Verify recovery on eviction and restart, duplicate delivery, missing messages and a stale response arriving after a newer command.
6. Update [Miniflare](../../tooling/cloudflare/miniflare.mjs), release packaging, seed tooling, smoke tests, benchmark setup and [release validation](../../tooling/xtask/src/release.rs). The validator currently requires three bindings and reads the first migration. Validate class names, keys, storage type, environment isolation, queues, resources and the full applicable configuration. Remove checks that infer authentication from the presence of `IDENTITY_DB` only once the replacement is mandatory.

### W2–W4 · First milestone and blocking proof

Refactor `runtime/identity.rs`, `accounts.rs`, `invitation.rs`, `routing.rs`, `platform.rs`, `school.rs`, `projection.rs` and `onboarding.rs`. Replace the unconditional Platform policy read on ordinary school requests. Move membership discovery to Account and check live membership when resolving profiles. Keep operator and support operations scoped to their existing checks.

Provision from a durable Platform reservation. School records the initial owner, school configuration and a resumable manifest. Seed each required year with idempotent chunks, validate expected counts and publish school readiness only after all mandatory writes succeed. Keep incomplete schools out of discovery. Test both empty-school and full wizard flows, including failure near the current 100,000-row generation guard. Retain pinned catalogs and invitation semantics.

Run this sequence on native and packaged Worker builds with two schools, two years, a student, guardian, teacher and staff member. Use the same credentials across each access change.

1. Open a roster using only a class ID. Repeat with a warm route. Assert zero School and Platform policy calls on the warm, year-resolved request. Attempt a conflicting year and another school’s ID.
2. Save attendance, submit, retry and read immediately. Verify the same response, history, roster and permissions as the baseline.
3. Race two students for the final seat. Inject a failure between closing and opening placement. Verify exactly one winner and no orphan. Repeat with the second year offline, losing the post-commit response and replaying duplicate revisions.
4. End a teacher assignment, disable a teacher, relink staff, remove a guardian and suspend the school separately. After each successful mutation, replay the original session against the year, finance, inbox, thread, dashboard and file paths as they become available. Check the existing discovery exceptions.
5. Evict an archived year, change access while it sleeps and activate it again. Drop the final restriction event, create a cursor gap and start a snapshot during a revocation. Verify denial until the current state is installed.

**Stop here if the model fails.** A stale authorized read, duplicate active placement, required new client input or dependence on Platform for each warm academic call invalidates the design. Resolve that before porting the remaining routes.

### W5–W10 · Domain-specific work

- **Academics.** Update `runtime/timetable.rs` to take an authorized, versioned year snapshot, solve outside storage, then recheck policy, roster and inputs before atomic replacement. Preserve HTTP 409 `TIMETABLE_INPUT_CHANGED`. Test overlapping years for shared resource or teacher conflicts. Where the current rule spans years, reserve intervals in School. Keep grading, teacher corrections, publication and replacement history together. Pin the applicable template and audience for family feedback.
- **Finance.** Route all fee and payment commands to SchoolFinance. Persist a unique source revision for each billing trigger and a receipt for existing payment keys. Test duplicate enrollment events, fee changes, reversals, refunds, overpayment, allocations and reconciliation against closed years. Keep finance calculations authoritative even when analytics is offline.
- **Delivery.** Update `runtime/dispatch.rs`, `messaging.rs`, `providers.rs` and `notifications.rs`. Partition school and administrative outboxes, including identity delivery where appropriate. Claim a job durably, reserve a quota slot with an attempt ID, send outside SQL, then record the outcome. After an ambiguous send, reconcile by provider ID or retain for review. Never blindly resend. Test simultaneous OTP, admin and school traffic sharing a provider. Current [production configuration](../../apps/cloudflare/wrangler.production.jsonc) sets push at 50/s and email and WhatsApp at 10/s each. Verify actual provider scopes before launch.
- **Conversations.** Authorize recipients and reserve the thread ID before creation. Commit notes with monotonic sequence and read positions using a maximum. Publish the inbox delta once per revision. Catch the index up before acknowledging actions that must immediately affect lists or counts. Rebuild dropped deltas and test resolution racing a reply.
- **Analytics.** Keep summaries and indexed history per school. Deduplicate per producer, support tombstones and rebuild into a shadow generation from consistent source snapshots. Compare to a full recomputation before switching generations. Send only required aggregate facts to Platform. Apply current actor scope before filtering, counting or paginating.
- **Files and imports.** Update `runtime/files.rs`, `documents.rs`, `imports.rs` and `demo.rs`. Keep private R2 object keys and signed-link behavior compatible. Pin year or ledger facts at document issuance and allocate each number once. Guard cleanup against active references and failed uploads. Persist an import manifest, row identities, target receipts and the current approval semantics. Preserve the existing batch atomicity and error order. Verify retries cannot duplicate rows, documents or notifications.

## 6. W11 · Qualification

Run the following against the implementation from the backend root. These are acceptance steps, not results of this proposal.

```sh
cargo xtask verify
cargo xtask behavior
cargo test --locked -p edaya-tests --test contracts --test sqlite -- \
  partitioned_contracts late_failure_cannot_orphan_a_student \
  ended_assignments_and_inactive_teacher_block_the_same_session \
  revoked_or_relinked_staff_cannot_reuse_the_old_membership
cargo xtask check
cargo xtask build fixtures && node tooling/cloudflare/dispatch-test.mjs
cargo xtask staging dry-run
cargo xtask benchmark
```

Run both [client integration suites](../../README.md#full-client-integration) unchanged, `bun run repo test rust` in the frontend and `dart run edaya_repo:repo test rust` in mobile. Confirm identical schema fingerprints and no client changes. Use isolated hosted staging to verify behavior that [local staging](../staging.md) cannot establish, including provider callbacks using test destinations, real TLS, cookies, PDF rendering and loaded objects.

| Release gate | Pass condition |
| --- | --- |
| Contract | The pinned OpenAPI hash matches, all 786 routes are accounted for, the 1,908 native dispatch cases and adapter suites pass, and every reviewed route has an executable case or explicit evidence of unchanged behavior. No unexplained wire or authorization differences. |
| Data | Every source table, cross-owner constraint, view, trigger and JSON dependency has a recorded disposition. Separate databases pass foreign-key, [query plan and cost checks](../sql-performance.md). Cold rebuilds and retries reproduce the correct committed state. |
| Failure | Zero stale successful access after completed restrictions, duplicate charges, orphaned placements, lost acknowledged writes, unexplained sends or partial atomic batches. Restart tests drain recoverable work. Ambiguous external outcomes remain visible for reconciliation. |
| Performance | Compare p50, p95 and p99 by operation with the W0 baseline at matching load. Proposed gate at baseline load is at most 10% p95 regression per critical workflow. At target peak, require the latency budget agreed in W0, zero sustained overload and a backlog that drains after bursts. |
| Operability | Demonstrate alarms, queue pause/resume, bounded retries, failure inspection, replays, observability and recovery in staging. Verify a fresh installation with no production data or staging secrets. |

### Load and cost validation

Run the [offline usage and cost simulator](cost.md) with `node tooling/cloudflare/do-cost/run.mjs`. Its editable scenarios apply a local Worker profile to the load assumptions below.

Use the earlier simulator inputs as a scenario, not a forecast. With 100 schools, 1,500 students per school, 1.2 accounts per student, 25% daily activity and 61 calls per active account, the scenario produces 2,745,000 requests per day. At eight active hours and a 26× peak, that is about 2,478 public requests/s. At 22 days the total is 60.39 million public requests per month.

For a 10% busiest-school share, 95% current-year share and an illustrative 63 annual calls per 100 public requests, the busiest year sees about **148 direct requests/s** before synchronization, retries and background work. With 50 years, 5,000 possible year objects do little to diffuse today’s attendance spike. Repeat with 1,000 schools, one 10,000-student school, year rollover, synchronized attendance, report publication, a large announcement and a storm of session checks. Vary school concentration independently of aggregate load.

- Trace calls per public operation by class, hottest instance, completion latency, overload errors, SQLite rows read and written, stored bytes, active duration, alarm wake-ups, queue age, delivery retries, revision lag, recovery time and pending restriction age. Keep identities and tokens out of telemetry.
- Replace simulator assumptions with measured fan-out, including Account checks, opaque Identifier lookups, projection writes, conversation authorization, retries and limiter reservations. Compare cost per active user and school against the original system using the same workload and plan. Report Worker, queue, storage and provider costs separately.
- Test the busiest instance against the published [Cloudflare limits](https://developers.cloudflare.com/durable-objects/platform/limits/). The 1,000 requests/s per-object figure is a soft limit. Actual saturation depends on work per call. Track projected storage against the applicable plan, including the 10 GB paid SQLite limit per object. If a hot year misses its budget, profile query plans, write amplification and batch sizes before considering a further partition.

## 7. Clean cutover runbook

1. **Prepare fresh resources.** Staging reuses `edaya-staging-api` and its queues, adds ten fresh namespaces in migration `v2` and isolates files under `rust/v2/`. Keep all three original namespaces and their files. Production uses a replacement Worker, fresh Durable Object namespaces, isolated queues and a separate private bucket. Keep the public API origin, issuer, audiences, allowed origins and callback URLs unchanged. Audit operator bootstrap, signing and encryption secrets, bindings and trusted origins without copying staging values into production.
2. **Declare all ten classes together.** Update the [example](../../apps/cloudflare/wrangler.example.jsonc), [staging](../../apps/cloudflare/wrangler.staging.jsonc) and [production](../../apps/cloudflare/wrangler.production.jsonc) configurations and the packaging checks. For a new Worker using the repository’s current [Wrangler migration format](https://developers.cloudflare.com/durable-objects/reference/durable-object-class-migrations-legacy/), declare all ten in the initial `new_sqlite_classes` list. Keep existing deployed migration history intact. This step provisions classes. It copies no rows. Test the pinned toolchain before any hosted release.
3. **Enforce stops before deployment.** Exercise `PAUSE_API`, `PAUSE_SCHEDULER` and `PAUSE_JOBS` for API admission, cron, queue consumers, alarms and in-flight leases. A pause must preserve work, avoid exhausting retries and allow deterministic resumption. The [release checks](../ci.md#qualification-and-recovery) allow only three public discovery GETs and CORS preflight during API pause. Protected reads and all commands return 503. Test the exact modules privately in Miniflare before attaching the domain.
4. **Rehearse on isolated staging.** Seed synthetic actors, schools and years via the private fixture path. Run W11 twice from empty namespaces. Stop during a promotion, payment and provider attempt. Recover each with the same data. Confirm the production build excludes seed capabilities, demo data and test credentials. Do not run an account import or copy staging sessions.
5. **Prepare production with traffic closed.** Confirm the stated empty-data assumption, including outstanding uploads, pending jobs and external effects. Verify the replacement privately with read-only checks and required bootstrap configuration. Confirm no old consumer or alarm can send on the replacement’s behalf. If the existing environment contains business writes, stop and reassess before routing.
6. **Switch once.** Keep public writes closed while moving the existing custom domain to the qualified Worker. Check hostname, TLS, CORS, discovery, JWKS, unauthenticated denials and protected access. Open the API, then resume the scheduler and consumers. Observe the first account, school, academic, finance and messaging workflows. Avoid splitting traffic between independent stores.
7. **Recover according to the write boundary.** Before the first durable business write or external side effect, restore the prior verified route if needed. After either occurs, pause affected operations, retain the new namespaces and queues, reconcile pending decisions and ship a fix or a tested code-only fallback compatible with those same stores. Routing back to the empty old system would hide new data. Check [Cloudflare rollback constraints](https://developers.cloudflare.com/workers/versions-and-deployments/rollbacks/) during rehearsal.
8. **Close out.** Review traces, error rates, pending work, ledger totals and billing measurements after the first peak and scheduled cycle. Update the repository architecture, staging, CI and operational guides. Remove obsolete Identity routing, the three-object test harness and legacy configuration from the release path. Retire old hosted resources separately after verifying ownership and retention requirements.

**Definition of done** — all ten classes serve the same contract from fresh stores, both existing clients pass, current permission and enrollment guarantees survive failures, and the release can be recovered without losing a newly accepted write.
