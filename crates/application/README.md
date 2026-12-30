# Application workflows

Callers invoke business operations with Rust values. The owning core implements local domain rules and services. This crate coordinates multiple cores, commits and external effects. It also supplies shared entry points for authorization, entity edits and transaction completion.

| Caller | Calls | Supplies |
| --- | --- | --- |
| HTTP handler | Application entry point or core service | Decoded input and the current transaction's repositories |
| Worker, queue or alarm | Application workflow | Implementations of the workflow's ports using private calls, SQL transactions, provider bindings and timers |
| [Native tests](../../testing/application/tests) | The same application functions | SQLite connections, a controlled clock and deterministic failure points |

The [crypto adapter](../adapters/crypto) implements the Identity entropy and signing ports, bearer token verification and the invitation vault. The cores depend on their own domains and ports. School and Platform share kernel contracts. No core depends on the application, another core or a host. The application uses core services, kernel contracts and portable libraries for serialization, hashing and signature image validation. The dependency policy and [layer tests](../../testing/backend/tests/core_layers.rs) enforce those directions.

## Transactions

The use case defines which writes must succeed together. The host controls the physical transaction. The closure passed to [native transaction](../adapters/sqlite-native/src/lib.rs) or [Durable Object transaction](../adapters/sqlite-do/src/lib.rs) is synchronous and receives a store scoped to the transaction. Return a failure to roll back. Keep calls to providers, remote owners and the solver outside the closure. Cloudflare can replay guarded closures after a lease changes.

- [Enrollment](../core/school/src/services/enrollment/mod.rs) commits the placement change, its billing work and notification materialization together. The SchoolFinance wake is a later handoff. Only acknowledge the token observed before the call. A successful handoff leaves a newer token pending.
- [Identity](../core/identity/src/services/mod.rs) separates the transaction result from the authentication result. Failed proof counters commit even when the caller gets a denial. Storage failures roll back the transaction. The Cloudflare coordinator stages patches for the Account and Identifier owners.
- [Social linking](src/identity/social.rs) checks the first invitation against the verified contact, commits the selection in Identity and asks School to accept it. Only a confirmed acceptance advances Identity. Retry the same ID with the same session so School can recheck the contact and accepting subject even after the invitation leaves the pending list.
- [School creation](src/onboarding.rs) resolves the verified email, reserves the invitation and school in Platform, commits setup and a receipt in School, checks readiness, then publishes in Platform. A confirmed rejection of a new school releases the reservation. An ambiguous result, failed readiness check or failed publication preserves it. Retry with the same identifiers and payload. An abandoned reservation still needs that retry.
- [Timetables](src/timetable.rs) snapshot authorized inputs, solve outside storage, then reload and compare the complete revision before applying sessions. A stale revision aborts the write.
- [Files](src/files.rs), [documents](src/documents.rs) and [imports](src/imports.rs) separate authorization and reservation from external reads, parsing, rendering and writes. A failed acknowledgment leaves durable cleanup work. Import failure markers run in a fresh transaction after rollback.
- [Deliveries](src/delivery.rs) use a committed attempt, quota reservation, external send and matching receipt. An ambiguous provider result is retained for review. [Projections](src/projections.rs) acknowledge only after publication. [Jobs](src/jobs.rs) specify bounded maintenance and retry intent. Each host implements scheduling.

There is no global SQL transaction spanning independent owners, storage buckets or providers. A new host needs durable implementations of the ports, including idempotency, concurrency control and recovery. The native tests establish a portable execution path. The deployable server remains the ten-object Worker.

## Driving an operation from another host

1. Authenticate the principal and apply [privileged access checks](src/access.rs). Resolve the current school policy through the platform port.
2. Open the store inside the host transaction. Construct [Scope](../core/school/src/services/access/session.rs) from the principal, selected school, role, year, clock and policy. The school entry point rechecks live membership, teacher access and suspension. Only the manager and capabilities queries can inspect a suspended school through this scope.
3. Call [Operation::execute](src/school.rs) with the scoped use case. On the primary school store, wrap the call in `Operation::on_primary` to record usage in the same commit. Placement calls `enrollment::change`, which also requests billing and materializes notifications. Return errors from the closure so the host rolls back all writes.
4. Arm durable recovery before accepting work and run `Operation::after_commit` only after success. The application chooses which effects to emit. The adapter implements publication, timers and transport. [Platform completion](src/platform.rs) handles the final outcome after any guarded replay. Its failure audit runs outside the rolled-back transaction.

The [native driver](../adapters/sqlite-native/src/lib.rs) and [workflow tests](../../testing/application/tests/workflows.rs) show this sequence. [School tests](../../testing/application/tests/school.rs) cover mixed document batches, late storage failures, calendar edits and revoked access. A domain denial affects one batch item. A storage failure rolls back the whole batch and its receipts.

For multi-step work, implement the specific port on a host struct. The [native school host](../../testing/application/tests/school.rs) implements both `TimetablePlanning` and `DocumentProcessing`. Each port method opens a transaction only for its own local work. The tests assert the connection is back in autocommit mode during solving, rendering and storage I/O. [Identity tests](../../testing/application/tests/identity.rs) verify the same property during proof delivery.

## Ownership and verification

Look up a method and path in [operations.csv](../../docs/durable-objects/operations.csv). Join its family to [boundaries.tsv](boundaries.tsv) for the use case, ports, transaction and recovery, and to [families.csv](../../docs/durable-objects/families.csv) for participants, authorization and scenario evidence. [Private calls and triggers](private.tsv) group the internal commands by workflow. Routing, HTTP response encoding, Durable Object keys, physical replication, guarded replay, queue acknowledgment and provider protocols remain adapter work.

| Check | Evidence |
| --- | --- |
| `cargo test --locked -p edaya-application-tests` | Direct calls with native SQLite, including the shared scenarios. |
| `cargo xtask behavior` | Runs the [shared suite](../../contracts/README.md#shared-behavioral-tests) on native SQLite and Miniflare and compares the results under `.local/behavior`. |
| `cargo xtask check` | Dependency policy, static inventory, formatting, native and Wasm Clippy, workspace tests and synthetic seed checks |
| `cargo xtask cutover --parity` | Rebuilds the ten-object reference from Git revision `85eca6513caec93be19ae791cf5736eb80020ba2` and the working tree. Runs the partition, annual and queue scenarios on each. Both Workers run the complete shared behavioral suite and must match the native SQLite results. The two Workers are also compared on status, headers and body hashes for the 71 pinned HTTP cases. Records local hashes and responses under `.local/hexagonal`. Requires the reference commit locally. |
| `cargo xtask cutover` | Existing Phase 0 gate and local benchmark review |

The inventory establishes coverage of routes and entrypoints. A family assignment alone does not demonstrate every possible failure or concurrency interleaving. Use the real Worker suites for the distributed protocol and the native suites for repeatable failures between commits.
