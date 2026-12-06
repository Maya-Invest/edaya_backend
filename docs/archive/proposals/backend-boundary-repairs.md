# Backend architecture boundary repairs

Proposed on December 2, 2026 for the current TypeScript backend.

Keep notification jobs and delivery history in School PostgreSQL, scheduler deadlines and leases in D1 or local SQLite, and identity records in the Account database. The API composes these implementations. Existing web and mobile routes, payloads, error codes, HTTP statuses, and URLs remain supported throughout the rollout.

## Delivery order

| Order | Change | How to land it | Depends on |
| --- | --- | --- | --- |
| 1 | Translate person-identifier conflicts in the Postgres adapter | One small PR. It establishes how to test a storage boundary through both the adapter and its caller. | Nothing |
| 2 | Move notification persistence behind typed operations | Two PRs, landed back to back. Move the writer and reads first, then the dispatcher and recovery. Each PR runs against the existing outbox. | Nothing |
| 3 | Extract the D1 and local SQLite scheduler adapter | One PR. | Nothing |
| 4 | Move Identity SQL into the Account adapter | One PR covering directory queries, signing-key persistence, and credential expiry. | Nothing |
| 5 | Put teacher quick-code issuance behind an application operation | One PR. | 4, so both use the same Account composition |
| 6 | Use attachment IDs for portrait decisions | Two releases. Add and populate references first, then switch application reads after verifying the backfill and old-writer compatibility. | Nothing |
| 7 | Authorize the EDaya Spark guardian resolver through a policy | Two PRs. Add the policy and report unverified email matches first, then enforce them. | Nothing |
| 8 | Move invitation acceptance rules into Account | One PR. | 4, so both use the same Account composition |
| 9 | Move the session invitation query into School | One PR. | Nothing |

Change 7 closes a cross-school read and should go first. Changes 1, 3, 6 Release A, and 9 can proceed in parallel with 2 and 4. Start Release A early, because Release B waits on a measured compatibility window. Changes 2 and 3 both edit package manifests and the dependency allow-list; coordinate those edits. Changes 8 and 9 both touch invitation code in the API; land them one after the other.

Changes 1 through 5 and 7 through 9 change code only and need no schema migration, so each rolls back by reverting the PR. Change 6 is additive and rolls back as described in its section.

### 1. Person-identifier conflicts

Today `ManagedEntityService` walks the error `cause` chain and matches PostgreSQL code `23505` and the four `*_school_identifier_uidx` index names. [Current error translation](../../package/domain-service/src/services/entities/managed-entity-service.ts) · [Database index definitions](../../package/adaptor-postgres/drizzle/0054_visible_identification.sql)

Introduce a storage-neutral identifier conflict in the repository contract. In `@edaya/adaptor-postgres`, translate the unique violations for the four school-scoped student, guardian, teacher, and staff identifiers. Handle wrapped driver errors from single and batch writes. Let other constraint violations retain their original meaning. In `ManagedEntityService`, map the typed conflict to the existing `IDENTIFIER_UNAVAILABLE` error with its `{ field: 'identifier' }` details. Keep the current pre-write checks and transaction rollback.

A unique violation aborts the PostgreSQL transaction. Document the typed conflict as terminal for the enclosing transaction: a caller may not catch it and keep writing in the same transaction, because every later statement fails with `25P02`. A caller that needs per-row recovery must use its own savepoint.

The identifier correction command saves through the same managed entity service, so it gets the same translation. [Identifier correction](../../package/domain-service/src/capabilities/setup/setup-workflow.ts)

**Acceptance.** Exercise a real database constraint collision directly through the adapter so the service pre-check cannot mask the result. Cover an unrelated unique violation as a negative case. Through the service, confirm the public error, full batch rollback, and that different schools can use the same identifier. Cover a collision raised by the identifier correction command. [Existing identifier suite](../../package/domain-service/tests/services/managed-entities/person-identifier-uniqueness.integration.test.ts)

### 2. Notification SQL

Today notify runs about 28 SQL statements across six files through `NotifySql`, built from Drizzle by `createNotifySqlFromDrizzle`, and declares `drizzle-orm` as a production dependency. The API gives the writer an executor that follows the active School transaction and gives the dispatcher its own connection. [Notification SQL interface](../../package/adaptor-notify/src/store/types.ts) · [Current composition](../../apps/api/src/runtime/shared/create-api-runtime.ts)

Give `@edaya/adaptor-notify`, the consumer, a type-only store contract. Expose operations in delivery terms, including tenant-scoped enqueue and cancellation, claiming and renewing a job, completing an attempt, and acknowledging an event batch. Contract types describe deliveries, not table rows: the current `Notify*Row` shapes become private to Postgres. The contract file imports nothing except `@edaya/core` types, so type-checking Postgres does not pull in the email, push, and SMS adapter types. Implement the contract in `@edaya/adaptor-postgres`. The API injects the implementation. Keep driver types, table rows, SQL strings, and executor selection private to Postgres.

The dependency rules cannot express this edge today, so the first PR also changes them:

- Add a `./store` (or similarly named) export to the notify package manifest; it currently exports only `"."`.
- Add `@edaya/adaptor-notify` to the allowed dependencies of `@edaya/adaptor-postgres`.
- Teach the dependency checker per-edge, per-subpath type-only rules. It currently reduces every import to its package name and applies one global type-only list. [Dependency graph rules](../../tooling/repo/lib/dependency-graph.ts)

- **First PR.** Move job creation, command recipients, device registration, status lookups, inspection reads and their audit writes, messaging-health queries, WhatsApp receipts, and template-status storage. Resolve the active School transaction on each writer operation. Business changes, invitation changes, and their notification intent must commit or roll back together.
- **Second PR.** Move job scans, claims, lease renewal, per-installation and per-channel attempt writes, interrupted-submission recovery, completion, and delivery-event replay. Use the independent dispatcher connection after commit. Keep the current conditional writes atomic, including completion with its event batch and acknowledgement of the exact batch applied. Delivery routing, current-recipient checks, and provider calls stay in notify. Update callers and test harnesses, including the Worker adapter parity test and the account invitation link integration test, then remove `NotifySql`, the Drizzle factories, and notify's production Drizzle dependency. [Job dispatch](../../package/adaptor-notify/src/jobs/send-job.ts) · [Event replay](../../package/adaptor-notify/src/jobs/delivery-events.ts) · [Worker adapter parity test](../../apps/api/tests/runtime/test-worker-adapter-parity.test.ts)

Between the two PRs, Postgres owns the writer's SQL while the dispatcher still issues raw SQL against the same tables. Land the second PR immediately after the first so that split ownership does not persist.

**Acceptance.** Use the native outbox suite for rollback, competing dispatchers, expired leases, tenant isolation, invitations, and retry of only the affected channel or installation. Verify that an uncertain submission keeps its existing retry behavior, and that a failed School event callback replays the batch without resending to the provider. Run the inspection, messaging, and webhook tests through the new wiring. Keep the existing outbox schema and scheduler signals in both PRs so a code rollback can resume pending jobs. [Native outbox suite](../../tooling/integration-tests/src/native/notification-outbox.test.ts) · [Notification integration suites](../../package/adaptor-notify/tests)

### 3. D1 scheduler package

Create `@edaya/adaptor-d1` for the existing `SqliteScheduler`, its admin operations, and the scheduler SQL migrations. Export a Worker-safe entry point for the D1 binding and a separate Bun-only entry point that accepts a local SQLite file path. The API and CLI continue to resolve configuration and the existing local state directory. The CLI keeps its Wrangler transport and imports scheduler operations through package names instead of relative paths into API and service source. This covers both the scheduler and maintenance commands; the maintenance command also reads `maintenanceJobKeys` by a relative path into service source. The service keeps ownership of `SchedulerPort`, `SchedulerAdminPort`, and scheduling policy. [Scheduler implementation](../../apps/api/src/runtime/shared/adapters/sqlite-scheduler.ts) · [Admin implementation](../../apps/api/src/runtime/shared/adapters/sqlite-scheduler-admin.ts) · [CLI wiring](../../tooling/repo/ops/scheduler.ts) · [Maintenance command](../../tooling/repo/ops/maintenance.ts)

Resolve the current reverse dependencies during extraction:

- **Work-reference validator.** `isSchedulerRef` lives in the API's queue dispatch module and repeats the maintenance job keys as literals. Move one validator into the new package, derive it from the maintenance keys, and have queue dispatch import it from there. [Queue dispatch](../../apps/api/src/cron/scheduler/dispatch.ts)
- **Lease and retry settings.** `schedulerLeaseMs` and `schedulerMaxAttempts` are runtime values from `@edaya/service`. Supply them from composition.
- **Maintenance job keys.** The admin adapter also imports `maintenanceJobKeys` as a runtime value from `@edaya/service`. Move the list to `@edaya/core` scheduling, beside the cron helpers, or supply it from composition.
- **Cron helpers.** Import `computeNextRunAt` and `validateJobCron` from `@edaya/core`, not through their service re-export.

Register the package in the dependency graph with type-only access to service ports. Add Miniflare to the package's development dependencies if the D1 tests move with it. Point both Wrangler environment configs, the local migration runner, and fixtures at one migration directory. Preserve the binding name, database IDs, local filename, migration journal, and migration filenames and contents. [Scheduler ports and settings](../../package/domain-service/src/ports/platform/job-scheduler.ts) · [Worker configuration](../../apps/api/wrangler.jsonc) · [Local migration runner](../../apps/api/src/runtime/local/scheduler-database.ts)

The admin operations build SQL text by interpolation because the remote transport is `wrangler d1 execute --command`, which takes no bound parameters. Their safety depends on validation. Keep reference and cron validation inside each package admin operation, never only in its callers.

**Acceptance.** Run the same claim and lease tests against Miniflare D1 and Bun SQLite. Open a pre-extraction database with pending work and verify its deadlines, leases, retry counts, and migration history. Exercise local CLI inspect, replay, reconcile, and maintenance configuration on a disposable fixture. Reject references and cron values containing quotes or SQL fragments. Verify the remote CLI command construction and Worker bundle, including that the Worker entry point never imports `bun:sqlite` or `node:fs`. [Scheduler integration and upgrade suite](../../apps/api/tests/cron/d1-scheduler.integration.test.ts)

### 4. Identity persistence

Expose typed Account operations for directory lookup by contact or subject, loading and initializing signing keys, and purging expired credentials. Put the SQL and driver-result mapping in `@edaya/adaptor-account`, whose migrations own these tables. The token issuer keeps key generation and signing. The runtime keeps scheduling cleanup and retrying unsynced notification languages. Replace raw database access in these paths with the new operations. [Directory](../../apps/api/src/identity/directory.ts) · [Signing keys](../../apps/api/src/identity/jwt-keys.ts) · [Cleanup](../../apps/api/src/identity/runtime.ts)

- **Directory.** The Account repository already derives the messaging contact with the single-contact fallback. Reuse that rule while preserving directory visibility and ordering. The directory also normalizes email and phone input with its own expressions. Confirm they match Account's normalization, then use Account's and remove the copy. [Account repository](../../package/adaptor-account/src/repository.ts)
- **Signing keys.** Initialization currently races: two processes starting on an empty database can each insert a key, and the active key is chosen by `created_at` alone. Make initialization insert only when no key exists, under an advisory lock or an `INSERT … WHERE NOT EXISTS`, and choose the active key by `created_at, id`.
- **Cleanup.** Move the list of expiring tables and the extra hour retained for challenges into the adapter.
- **Staging fixture sessions.** The staging fixture entry point checks for fixture provenance with a raw query on `identity.security_event` before issuing a bootstrap session. Expose that check as an Account repository operation and remove the entry point's Drizzle query. [Staging fixture entry point](../../apps/api/src/identity/entries/staging-fixtures.ts)

**Acceptance.** Verify pending-invitation accounts and revoked contacts stay excluded. Reopen a populated database and verify an existing token against the same published keys. Run concurrent initialization on an empty database and verify exactly one key is stored and every process signs with it. With a fixed clock, check expiry cutoffs, the extra hour retained for challenges, and language-sync retry after cleanup. Verify that the fixture session command still refuses an account without fixture provenance. [Directory tests](../../apps/api/src/identity/tests/messaging-primary.integration.test.ts) · [Token and restart tests](../../apps/api/src/identity/tests/unified-router.integration.test.ts) · [Language retry tests](../../apps/api/src/identity/tests/notification-language.integration.test.ts)

### 5. Teacher quick-code issuance

Today the HTTP route performs staff authorization, teacher and account eligibility checks, contact filtering, and expiry selection, then calls the Account adapter. Expose actor-scoped School operations for quick-code options and issuance. School owns staff authorization, teacher linkage and eligibility, and expiry choices from the school calendar and time zone, using an injected clock. Call Account through a narrow port owned by `@edaya/service` and wired in the API. Account owns eligible verified contacts, reservation, delivery, and activation. The route translates HTTP and delegates. Keep the existing sign-in eligibility recheck and loopback-only reveal behavior. [HTTP workflow](../../apps/api/src/routes/teacher-quick-code.routes.ts) · [Expiry calculation](../../apps/api/src/identity/quick-code-expiry.ts)

The route maps the new operation errors back to the current statuses:

| Status | Cases |
| --- | --- |
| 404 | Feature disabled; teacher missing or in another school; school missing |
| 403 | Caller is not staff; caller is a service account; access policy denies the link |
| 409 | Teacher inactive or unlinked; account not active; contact or expiry unavailable |

The current route turns any error from the access policy into 403. Map only authorization errors to 403 and let other failures surface as server errors.

The Account adapter's `issue` method already commits a reservation keyed by request ID before delivery, returns the recorded state for a replay on the same target, and activates an accepted send only if its request is still the latest reservation for that teacher and school. Preserve those semantics. The change is structural: split `issue` into application orchestration in Account (code generation and delivery) and atomic store operations in the adapter (reserve, read replay state, complete). Preserve code digests and the lookup of already-issued credentials. [Current reservation and activation](../../package/adaptor-account/src/teacher-quick-codes.ts)

A reservation can stay `pending` if the process stops after delivery and before completion; a replay then returns `pending` indefinitely, and the delivered code never works. Treat a `pending` reservation older than the delivery timeout as `uncertain`: it is never activated, a replay reports it as uncertain, and the staff member issues again with a new request ID.

**Acceptance.** Cover unauthorized and cross-school callers, inactive teachers and accounts, unavailable contacts, and calendar boundaries with a fixed clock. Verify each status in the table above, and that an unexpected policy failure is not reported as 403. Verify concurrent requests finishing in reverse order, repeated request IDs, failed or uncertain sends, and a stale `pending` reservation. The existing HTTP test must still issue, sign in, and reveal locally. A store-only test should need a database but no delivery transport. [Quick-code end-to-end test](../../apps/api/tests/routes/teacher-quick-code.integration.test.ts) · [Expiry tests](../../apps/api/src/identity/tests/quick-code-expiry.test.ts)

### 6. Portrait attachment IDs

Students already have `photoAttachmentId`. Guardians, staff, and teachers still have access decided by parsing their `photoUrl`. Extend the same representation to guardians, staff, and teachers. Keep `photoUrl` as a supported client field. Translate existing URL inputs at the API boundary and render the existing content URL in responses. Responses keep their current fields; exposing the attachment ID for the three new profile kinds is out of scope, so the published OpenAPI document does not change. Authorization, teacher portrait validation, and file retention should use the verified attachment ID. Include directory and roster read projections when checking client parity. [Core URL parser](../../package/domain-core/src/domain/school/profile-photo.ts) · [Portrait access decisions](../../package/domain-service/src/capabilities/files/profile-photo-access.ts) · [Existing student migration](../../package/adaptor-postgres/drizzle/0022_student_photos.sql)

- **Release A.** Add nullable, indexed columns and a re-runnable backfill. Resolve recognized legacy URLs only when the attachment matches the school, owner, and portrait purpose. Report unresolved or mismatched records and retain their current file references. Implement old-writer compatibility as a database trigger, because older API instances do not know the new column: when a write sets, replaces, or clears only the URL, the trigger updates or clears the ID to match. When a write changes the ID, the URL is written alongside it so older readers and a rollback see a consistent value. If both change and disagree, the ID wins. Count trigger corrections so the compatibility window can be measured. Re-verify existing student IDs in the same audit, because the original student backfill did not check school, owner, or purpose.
- **Release B.** Switch domain reads and writes to IDs. Update the private-file reference triggers and cleanup checks in a new forward migration. The current reference check scans all four profile tables by substring match on the decoded URL; with IDs it uses the new indexes. Keep the legacy URL and storage-key protection for unresolved rows. Abandoned-portrait cleanup currently covers students only; extend it to the three new profile kinds in this release with the same age threshold. Retire the compatibility trigger only after the correction count has stayed at zero for an agreed period and outstanding references are accounted for. The additive schema and synchronized URL field allow the application to roll back during this transition. [File reference triggers](../../package/adaptor-postgres/drizzle/0018_private_file_lifecycle.sql) · [Subsequent cleanup definition](../../package/adaptor-postgres/drizzle/0025_school_branding.sql) · [Abandoned-portrait cleanup](../../package/adaptor-postgres/src/stores/private-file-cleanup-queries.ts)

**Acceptance.** Test an upgrade from URL-only data, set/replace/clear by both writer versions, a write that changes both fields inconsistently, denied cross-school references, and repeated backfill. Confirm valid portraits retain the same access and client URL, cleanup retains files still in use, and abandoned portraits of every profile kind are collected. Compare web and mobile response fixtures for all four profile kinds and confirm the OpenAPI document is unchanged. [Private-file migration tests](../../package/adaptor-postgres/tests/private-file-lifecycle-migration.integration.test.ts) · [Student portrait tests](../../package/domain-service/tests/capabilities/student-photos.integration.test.ts)

### 7. EDaya Spark guardian resolver

Today the internal resolve route compares a single shared secret header, then calls `resolveGuardianForEdayaSpark` with repositories for every school, with no actor and no policy. The function returns guardians linked to the given subject and, separately, any guardian in any school whose stored profile email equals the email the caller sends, together with their children, classes, and grade levels. The caller-supplied email is trusted as is. Every other machine caller is an actor checked by a policy, and S2S keys are bound to one school; this route is a second, global credential outside that model. No behavior test covers it. [Resolve route](../../apps/api/src/routes/edaya-spark-internal.routes.ts) · [Resolver](../../package/domain-service/src/capabilities/edaya-spark/resolve-guardian-for-edaya-spark.ts) · [S2S admission](../../package/domain-authorization/src/access/access-policies.ts)

The route keeps authenticating the sibling secret, which is transport authentication, and then builds a named system actor for the Spark resolver. Expose the lookup as a School query that takes that actor. A new action, admitted only for that system identity, authorizes the query; staff, family, S2S, and other system actors are denied. The policy constrains results to guardians with access who are either linked to the subject or whose email is a verified contact of that subject in Account, read through the typed Account directory. The request's `email` field stays accepted for compatibility but only selects guardians when it is one of the subject's verified contacts. Stop exporting the repository-taking function.

- **First PR.** Add the actor, action, policy, and query. Keep the current email matching, and log each resolution where a guardian was matched only by an email that is not a verified contact of the subject, without logging the email itself.
- **Second PR.** After the log shows no such matches, or the affected records are corrected, enforce verified-contact matching.

The route path, secret header, request and response schemas, and its 401 and 422 responses stay as they are.

**Acceptance.** Cover a missing or wrong secret, a subject with guardians in two schools, a guardian without access, an email that is not a verified contact of the subject, and an email that is. Verify that the query denies every actor except the Spark resolver identity. Compare the response for a representative guardian before and after the change.

### 8. Invitation acceptance rules

Today the API's identity layer decides how an invitation claim is reviewed and completed. During review it compares the session's identifiers with the invitation contact to choose `accept`, `switch_account`, `sign_in`, or `register`, and limits the sealed claim to 15 minutes. During completion, inside the callback School invokes while redeeming the claim, it rejects a session whose contacts do not include the invitation contact, requires an authenticator for privileged invitations when `REQUIRE_PRIVILEGED_TOTP` is set, requires sign-in when the contact already has an account, and replays a prepared subject. Account exposes only the primitives these rules call. [Invitation claims](../../apps/api/src/identity/invitation-claims.ts) · [Account service](../../package/domain-account/src/service.ts) · [School redemption](../../package/domain-service/src/services/school-application.ts)

Expose Account application operations for reviewing and accepting an invitation contact. Account owns matching the session to the contact, choosing the review action, the privileged-authenticator requirement (its setting supplied at composition), the sign-in versus registration rule, and prepared-subject replay. School keeps invitation lookup, redemption, and the privileged flag. The API keeps rate limiting, claim sealing, the claim window, and HTTP translation, and passes the School contact and privileged flag to Account.

Keep the current error codes and statuses:

| Code | Status |
| --- | --- |
| `invalid_invitation` | 400 |
| `sign_in_required` | 401 |
| `invitation_account_mismatch` | 403 |
| `authenticator_required` | 403 |

**Acceptance.** Test the Account operations with mocked ports for a matching session, a mismatched session, a privileged invitation with and without a second factor, the requirement switched off, a new contact, an existing contact without a session, and replay with the same and with a different prepared subject. Keep the preview, accept, and invitation link tests passing unchanged. [Preview route tests](../../apps/api/tests/routes/test-invitation-preview-route.test.ts) · [Accept route tests](../../apps/api/tests/routes/test-invitation-accept-route.test.ts) · [Invitation link test](../../tooling/integration-tests/src/routes/test-account-invitation-link.integration.test.ts)

### 9. Session invitation query

Today the identity-only entry lists a signed-in person's pending guardian invitations by querying the invitation repository once per verified contact, and accepts an invitation by loading it and matching its contact itself. The invitation route then builds each list item by loading the school and guardian rows from repositories for every school, to add the school name and invitee name. [Identity-only entry](../../apps/api/src/lib/school-api/identity-only-entry.ts) · [Invitation routes](../../apps/api/src/routes/invitation.routes.ts)

Expose School operations that take the verified contacts supplied by Account: one lists pending guardian invitations with their display projection, and one accepts an invitation by ID after matching its contact. The API supplies the contacts and translates HTTP; neither the entry nor the route reads repositories. Keep the `School` and `Guardian` fallback names, the guardian-only scope, and de-duplication across contacts.

**Acceptance.** Verify that invitations for another person's contact, expired or accepted invitations, and non-guardian invitations are excluded; that an invitation reached through two contacts appears once; and that the list and accept responses are unchanged. [Session invitation route tests](../../apps/api/tests/routes/test-session-invitation-routes.test.ts)

## Client impact

None of the nine changes removes or renames a route, command, query, or field, or requires the web or mobile apps to call something new. Routes, payloads, error codes, HTTP statuses, and the OpenAPI document stay as they are. The EDaya Spark backend keeps its route, secret header, and payloads; after change 7 it receives only guardians it can prove through the subject or the subject's verified contacts.

## Verification across the nine changes

Add focused checks to the existing boundary suite as each move lands. The suite matches regular expressions line by line within a search path, which suits these rules:

| Change | Search path | Rejects |
| --- | --- | --- |
| 1 | `package/domain-service/src` | `'23505'` and `_school_identifier_uidx` |
| 2 | `package/adaptor-notify/src` | `drizzle-orm` imports and `SELECT`, `INSERT INTO`, `UPDATE … SET`, `DELETE FROM` |
| 2 | Notify store contract file | Any import other than `@edaya/core` types |
| 3 | `apps/api/src` | Imports of scheduler implementation modules |
| 3 | Worker entry point of `package/adaptor-d1` | `bun:sqlite` and `node:fs` |
| 3 | Wrangler configuration | Environments whose `migrations_dir` differs |
| 4 | The three migrated Identity files and the staging fixture entry point | `identity.` table references and `drizzle-orm` |
| 7 | `package/domain-service/src/capabilities/edaya-spark` | A resolver signature that takes repositories without an actor |
| 8 | `apps/api/src/identity/invitation-claims.ts` | `REQUIRE_PRIVILEGED_TOTP` and comparisons of session identifiers |
| 9 | Invitation routes and the identity-only entry | `repositories.` |

For quick codes, portraits, the Spark resolver, and invitations, use the behavior tests above to verify policy ownership and compatibility. Run the targeted suites in each PR and the repository qualification command before merge. [Boundary checks](../../tooling/repo/lib/boundaries.ts) · [Runtime boundary checks](../../tooling/repo/lib/runtime-boundaries.ts) · [Repository verification guidance](../../AGENTS.md)

```sh
bun run repo ci qualify staging
```
