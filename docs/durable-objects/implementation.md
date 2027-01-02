# Durable Object implementation log

The public boundary is the [pinned API](../../contracts/cutover/phase0.json). Local tests use disposable stores and synthetic identities. Keep both public hostnames on the existing service until W11.

The [application workflows](../../crates/application/README.md) own the sequence of business steps. This log describes the Cloudflare adapter, including partition ownership, replay, alarms and transport.

## W0 · Freeze the public contract

The [reference capture](../../contracts/cutover/README.md) records the original Worker, request corpus, wire expectations and workload. Compare against those files without regenerating them from the candidate. The route inventory uses the HTTP method and path template as its key, including routes without an operation ID. The cutover adds no client-supplied routing data.

## W1 · Runtime

Staging reuses `edaya-staging-api`, its queues and its bucket. It preserves migration `v1` and adds ten new SQLite namespaces in `v2`. The staging entrypoint exports the active Platform and School implementations as `PlatformV2` and `SchoolV2`. The original three classes remain unbound, with inert handlers. Staging files use `rust/v2/` to protect older files. Production uses a separate Worker, initial migration, bucket and queues. The [release validator](../../tooling/xtask/src/release.rs) checks all ten local bindings and the entire migration list.

The [operation inventory](operations.csv) compiles to a method and path resolver. Each [family](families.csv) defines authorization and replay expectations. The destination checks the private message version, its binding, the structured object name and the tenant. Ordinary HTTP requests cannot invoke the private command protocol.

The [storage inventory](storage.csv) assigns authoritative tables. The SQLite build script validates CREATE statements, resolves local foreign keys and derives writable columns from a build-time SQLite connection. Reference rows and local receipts can appear in multiple databases. The [native tests](../../testing/backend/tests/partitions.rs) use independent connections. The [Worker tests](../../tooling/cloudflare/partition-test.mjs) exercise the compiled Rust classes and alarms across a restart.

## W2 · Account and Identifier

An account owns its session, SID, MFA state, preferences, terms and account audit. Identifier names use a domain-separated keyed digest. A renewable credential resolves to an opaque account hint. Session restore and token issuance load the live account, session and TOTP requirement in one Account transaction. Only the requirement flag leaves the security store. Teacher-scoped sessions still check eligibility at School. Every bearer request verifies ES256, issuer, audience and time before checking the current account, session, expiry, security version and teacher scope.

Configure `EDAYA_SIGNING_KEY` once per environment with an unpadded base64url encoding of an ES256 P-256 PKCS#8 private key. Preserve the value across builds and restarts. The key determines the public JWKS key ID. Staging secret preparation and synthetic Worker fixtures generate distinct keys. The encrypted staging snapshot test retains the reference format and associated data. Production starts empty.

The identity service produces a request-local read set and writes. A single owner compares and commits in one SQLite transaction. For multiple owners the first in canonical order persists the participant set and a deadline before any other owner prepares. A durable commit or abort drives inbox delivery. A peer remains closed until it receives that decision. The leader aborts expired proposals and retries unacknowledged decisions from its alarm. Authentication failures still persist attempt counters. A storage failure rolls them back. See the [registration race](../../testing/backend/tests/identity_partitions.rs).

### Identity projection recovery

The [Account owner](../../apps/cloudflare/src/runtime/identity/owner.rs) arms an alarm before accepting a write. Language selection and administrative revocation save their Platform event in the same Account transaction as the change. [Identity](../../crates/application/src/identity.rs) attempts publication after commit. An interrupted attempt leaves durable work for the Account alarm.

When the owner is available, the alarm [reads up to 12 pending events](../../crates/adapters/sqlite/src/identity/store.rs) in insertion order and publishes outside the transaction. A failed publication leaves that event pending while the batch continues. After Platform confirms success, the owner deletes only the matching key and document in a new local transaction. Remaining work requests a wake within 30 seconds, preserving an earlier alarm. No Account scan or scheduled tick is needed.

| Private command | Recovery trigger | Executable evidence |
| --- | --- | --- |
| `language-copy` from Account to Platform | Account alarm retries the latest language for that Account. A delayed acknowledgment cannot erase a newer selection. | [Restart and delayed acknowledgment](../../tooling/cloudflare/identity-projection-test.mjs) |
| `project-revocation` | Account alarm retries the same audit event ID after a lost reply. Platform deduplicates it. | [13 events across two alarm batches](../../tooling/cloudflare/identity-projection-test.mjs) |
| `language-copy` from Platform to School | Platform publishes after commit and its alarm drains pending versions per School. | [Publication failure](../../testing/application/tests/workflows.rs) and [versioned replication](../../testing/backend/tests/sqlite/replication.rs) |
| `school-changes` | School alarm resumes publication from the last acknowledged cursor. | [Stale acknowledgments and replay](../../testing/backend/tests/sqlite/replication.rs) |
| `operation-retry` | Platform alarm sends retries to School even after a failed language update. | [Independent Platform effects](../../testing/application/tests/effects.rs) |

The [scheduled workflow](../../crates/application/src/jobs.rs) requests `transfer-resume` even when mail is disabled. With mail enabled it also signals Platform invitation delivery through `queue.recover`, including after a failed ownership request. See the [independent task failures](../../testing/application/tests/effects.rs), [ownership replay](../../testing/application/tests/administration.rs) and [queue restart fixture](../../tooling/cloudflare/dispatch-test.mjs).

### OTP delivery after a lost acknowledgment

For public OTP start and resend with a request ID, the first transaction records the challenge, quota, cooldown, request fingerprint and a private reference to the leader decision. It creates no code. An identical replay can resume only when the leader confirms commit and all acknowledgments. The alarm repairs decisions only. It never sends codes.

The challenge owner checks the transaction reference, lifecycle and original expiry under the same SQLite transaction that issues the code, stores its digest, removes the reference and marks delivery uncertain. Only the winning call receives the code for immediate delivery. A lost claim response, provider reply or status write leaves delivery uncertain. The user can verify a received code or request a replacement after cooldown. Earlier pending rows without the reference cannot be safely retried.

The guarantee is one provider submission per challenge. Start without a request ID keeps its existing behavior. Request IDs retain the existing five-minute lifetime. Once the request mapping is cleaned up, a later start can initiate a fresh challenge subject to the usual limits. Clients should use explicit resend for replacements. See the [alarm and restart fixture](../../tooling/cloudflare/otp-alarm-overlap-test.mjs).

## W3–W4 · Policy, membership and annual access

Account keeps candidate school IDs. Every discovery still checks the user's live profiles at those schools. The Platform subscription is established atomically with the initial directory or policy read. School supplies reference rows using the same protocol. Five minutes is an upper bound for a cache entry. A change to a watched source row causes rollback, synchronous invalidation of the affected live leases and re-execution of the original authorized command. Only an acknowledgement for the matching token retires a subscription. A tombstone prevents a delayed snapshot from restoring access. A reader whose subscription was revoked in flight can request a fresh snapshot up to three times in total. Writers process 32 readers at a time. A token watermark limits contention to eight rounds of subscriptions, each of which may span many pages. If a required reader is unreachable, the source cannot commit the change while that reader's lease is live.

The first annual slice routes rosters, draft attendance, submission and sheet detail. The Worker resolves a roster's class ID in a school-scoped directory. Daily and lesson sheet IDs use their existing formats. Credentials, headers and command bodies are unchanged. The receiving year checks its current reference and policy tokens in the same SQL transaction as the domain service. Placement and capacity stay in School. Reference refresh skips attendance history and receipts already owned by a year.

## W5 · Academics

The [annual router](../../apps/cloudflare/src/runtime/annual.rs) dispatches by school and academic year. The [selector](../../crates/adapters/sqlite/src/partition/selector.rs) reads the existing body, path and year header. The Worker caches resource lookups per school. A mismatched resolved year invalidates the hint. Unscoped lists can use the school-wide projection to preserve sorting and pagination across years.

SchoolYear runs scheduling, teaching assignments, attendance, grading, reports and feedback. Grading and feedback work resumes from year alarms. School keeps calendar, offering, capacity and placement changes in their original transaction.

School owns the 11 resource reservation routes. A class-level assignment excludes another class even in a different year. Where multiple years exist, the year delegates timetable generation and occurrence changes to the school calendar. This keeps other years' teacher bookings in the conflict check. The Worker runs the solver outside SQLite. The commit rechecks actor, policy and input revision, and advances a generation for the affected year so the lesson and attendance sheet refresh together. A year with unpublished changes cannot acknowledge the reservation barrier.

The Worker test records calls at the receiving objects. Four concurrent cold roster reads must succeed. A warm read must reach SchoolYear once with no School or Platform request. The test also races two classes in different years for a room and two lessons in overlapping years for the same teacher. Each race must return one success and one conflict.

## W6 · Finance

One SchoolFinance object serves all years for a school. Existing payment IDs, receipts, account keys, allocation rules and reversal checks stay in that ledger. School persists a billing wake with the placement transaction. It clears only the token it successfully delivered. Refresh inserts missing runs by ID and retains current cursors. The read-only SchoolAnalytics copy mirrors source edits and removals, including message deliveries. The executing object retains its own delivery attempts. A [finance alarm](../../apps/cloudflare/src/runtime/jobs.rs) advances the run with the local account changes and their outbox records.

## W7 · Inbox, preferences and delivery

SchoolNotifications serves school announcements, inbox and dispatch. Platform retains administrative invitations. Account holds preferences, while an Identifier for the normalized destination participates in shared verification limits. DeliveryLimiter uses the provider and quota scope, currently one primary scope per provider. Reusing an attempt ID returns the original time slot. Confirm these scope names against the provider accounts before launch.

The [queue consumer](../../apps/cloudflare/src/runtime/dispatch.rs) claims work. The [delivery workflow](../../crates/application/src/delivery.rs) reserves capacity and calls the provider outside SQL. A confirmed throttle allows retry. Leave uncertain outcomes for reconciliation. The queue test uses a synthetic transport and real local queues. It sends nothing to external providers.

Suppressed deliveries publish their status immediately. There will be no provider response for those attempts. An existing attempt can record its outcome by delivery and attempt ID even after the policy lease expires. New attempts must still check current policy and contact eligibility. On a cache miss, a reader drains pending changes before installing a new school snapshot.

## W8 · Conversations

The opening actor, school, command and request ID determine the thread address. The [Conversation owner](../../apps/cloudflare/src/runtime/conversation.rs) stores the participants, version, notes, read positions, command receipts, audit and durable projection events. A new database can recover only its own conversation, notes and read positions from the school inbox. No school roster, permission tables or school-wide reference subscriptions are needed.

SchoolNotifications checks live Platform and School leases and the current session. It resolves participants and permissions against its shared inbox. Each action registers a separate, durable pending ticket bound to the thread and a digest of the request. The private response includes the typed operation, verified actor and relationship facts. Conversation checks the binding, expiry and its local participants, then applies the same domain action rules, version check and idempotency receipt as the native service.

An upstream invalidation closes the lease before taking a watermark of pending actions. SchoolNotifications waits for those actions to finish or expire before acknowledging. A ticket lasts at most 15 seconds, capped by both upstream leases. The thread reserves the last 10 seconds for clock skew. It releases the ticket after its local transaction and before flushing to School, since updating the inbox can itself invalidate the lease.

School resolves notification recipients when it applies a newly inserted note in the deduplicated projection transaction. Retrying delivery cannot enqueue the same notice twice. The Worker test covers conflicting start retries, simultaneous replies, monotonic read positions, assignment removal and suspension.

The reduced schema applies to fresh databases. Existing development databases created by the previous build may retain obsolete tables. This preproduction change does not drop tables or delete existing data.

## W9 · Analytics and projection delivery

SchoolAnalytics runs overview, history and composed reads against a local replica. The original domain queries apply actor filters before counting and paging. Each producer captures changes and queues them in its local transaction. School applies an ordered, deduplicated event to its [relational projections](../../crates/adapters/sqlite/src/partition/reference/publication.rs). The command waits for pending row events before returning success. Alarms retry failed deliveries. A failed response can follow a durable local commit, so retries must retain the original command identity.

Readers request tables whose revisions have changed. A snapshot includes its target, base and resulting versions. When a release adds a table to an existing reader, the schema forgets that table's version and expires the lease on wake, so the next request loads the rows. Installation checks the base, pending owner writes, school and analytics row counts. The SQLite transaction exposes the new state together or retains the old one. The current rebuild uses the school projection and transactional replacement. It does not independently reconstruct that projection after complete loss of the School database.

## W10 · Files, documents and imports

School owns issuance facts, counters, attachment references and the import manifest. Publishing a report queues its bulletin inside SchoolYear, so each year keeps a read-only copy of the attachment records for school, teacher and student images. Finished PDFs stay in School. Rendering and object storage run outside the SQL transaction. Cleanup reserves a storage key before deletion and prevents a late attachment from binding it. The [upload manifest](../../crates/adapters/sqlite/src/partition/uploads.rs) reserves the import revision before storage, verifies its binding at commit and reclaims abandoned objects. Identical uploads retain the original revision. Approved groups advance the import generation in the same transaction as the changes. Year and finance readers refresh after that generation changes.

The [end-to-end test](../../tooling/cloudflare/annual-test.mjs) uses local R2, a simulated PDF renderer and synthetic users. It covers a numbered certificate, replay, signed download, a damaged link, CSV submission, duplicate upload, validation, confirmation and the resulting enrollment. It also checks payment and refund replay across promotion and import.

## Before launch

School still holds relational copies for cross-year reads, dependency checks, onboarding and bulk imports. Successful writes from several owners still reach it. Refreshes transfer a changed table as a unit even though installation batches the SQL. Measure the hottest school, active year, fan-out on revocation and snapshot sizes under load. Check high-volume onboarding, conflicting edits across year boundaries, delete races and recovery with interrupted deliveries before moving traffic. These are release risks for W11. No hosted resources were changed.

## Local checks

- `cargo xtask verify` checks the contract, workflow and storage inventories.
- `cargo xtask check` runs repository checks, the split-store contract corpus and the SQL plan inventory including generated snapshot queries.
- `cargo test --locked -p edaya-tests --test partitions --test identity_partitions` exercises independent native SQLite stores.
- `cargo test --locked -p edaya-application-tests` exercises application workflows directly with native stores and controlled providers.
- `cargo xtask behavior` runs the [shared behavioral suite](../../contracts/README.md#shared-behavioral-tests) on native SQLite and the local Miniflare Worker.
- `cargo xtask cutover --parity` also runs the suite on the pinned ten-object Worker. It compares both Workers against native SQLite and checks the pinned HTTP cases. See the [scope of parity checks](../../crates/application/README.md#ownership-and-verification).
- `cargo xtask cutover --http-only` builds the fixture Worker and checks real bindings and pinned wire behavior.
- `node tooling/cloudflare/dispatch-test.mjs` uses the fixture build to verify queue publication, retry, dead letters, provider outcomes and school creation replay.
- `cargo xtask cutover --dev` exercises a previously compiled local fixture build under `.local/cutover/dev` on loopback port 14982. Use the release comparison for qualification.
