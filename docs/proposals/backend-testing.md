# Backend testing specification

**Draft for review · 2026-11-30 · Backend only**

Developers should be able to change a business rule and exercise its success and failure paths without starting a database, seeding a school, or contacting a provider. Confidence at each external boundary comes from exercising the production adaptor against the service it uses. A small set of tests covers failures that arise only when the backend is assembled. Every change made under this specification must shorten qualification without losing coverage.

## Goal and budget

Integration is where the time goes. On 2026-11-30, local stage reports in `.ci-evidence/stages/` recorded the following. CI runs the three integration groups as parallel jobs, so the slowest group sets the integration wall time, about 5 minutes.

| Stage | Duration |
| --- | --- |
| Quality | 23 s |
| Unit (2,299 tests) | 27 s |
| `services` integration | 301 s |
| `adapters-http` integration | 300 s |
| `seed-native` integration | 160 s |

Most of that time is fixture setup, not assertions:

- **Migrations replayed for every database.** Each new PGlite instance or native database replays all 79 migrations. No migrated snapshot or template database is reused.
- **One file at a time.** Every lane runs its files sequentially, and the packages within a group run one after another.
- **One process per API file.** `apps/api` starts a separate process for each of its 39 integration files.
- **Fresh runtime per route test.** API route tests build a fresh runtime for each test, often with a light seed.

These are the targets, to be confirmed by the baseline below:

- **CI integration wall time:** 2 minutes or less, measured by the slowest group.
- **All integration groups run back to back:** 5 minutes or less.
- **Unit lane:** under 30 seconds after it absorbs the business tests that move into it.

[Integration groups](../../tooling/repo/ops/integration-groups.ts) · [API integration runner](../../apps/api/tests/scripts/run-integration.ts) · [Database pool](../../package/adaptor-postgres/tests/support/database-pool.ts)

## Coverage guardrail

Coverage is preserved only when all three checks hold for each change set:

1. **Line and branch coverage.** Coverage merged from the unit and integration lanes over production `src/` does not fall for any file. Integration coverage is not collected today. Collect it once for the baseline, then for every change set that moves or removes a test.
2. **Assertion ledger.** Every moved or removed test names the surviving test that reproduces the same failure: same input, same error code or outcome. Line coverage alone does not justify a deletion.
3. **Counts.** No required test is skipped, and each test runs exactly once across lanes.

Infrastructure changes (Track A) keep every test and assertion, so they need only the count check and a green run. Changes that move assertions (Track B) need all three checks.

## Three rules

1. **Each production adaptor owns its integration tests.** Exercise its public port through the real implementation and its direct dependency. Use disposable PostgreSQL for native database behavior and a provider sandbox or designated test account for a remote service. Use local fakes for unrelated dependencies.
2. **Every outbound port has a reusable local implementation.** Unit and application integration tests use the same fake. The port owner defines the observable behavior its callers depend on. Run the same contract cases against the fake and every production implementation of that port. A fake repository that serves reads must implement `forAccess` and `assertAccess`. Its scope evaluator is contract-tested against the SQL scope compiler.
3. **Each adaptor owns its configuration contract for every mode it supports.** The adaptor defines its settings, defaults, required bindings, and invalid combinations. The backend entry point selects an implementation for each environment and supplies the values. Test both decisions.

## Where a test belongs

| Question | Test and owner | What the test exercises |
| --- | --- | --- |
| Does this rule make the right decision? | Unit test in the domain, authorization, or service package | Real policy or use case, with a fresh local fake for each port it uses. |
| Do the route, policy, and workflow agree? | Application integration test in the service or API package | Real application components, local port implementations, and only the records the case needs. An HTTP case can call the router in process. |
| Can a caller rely on the same outcome from every implementation? | Shared contract defined by the port owner | The same inputs and assertions for the fake and real adaptors, including relevant failure outcomes. |
| Does our implementation work with the external system? | Integration test owned by the adaptor package | Actual schema, driver, protocol or binding. Cover integration-specific risks such as migrations, locking, pagination or provider acknowledgement. |
| Did we assemble and deploy the intended backend? | Profile tests in the API package and focused smoke tests at the composition boundary | Adaptor selection, real bindings, and handoffs such as a committed outbox job reaching the worker. |

Choose the cheapest test that can reproduce the failure. For example, test recipient eligibility in the service, school-scoped persistence in the SQL adaptor, and transaction participation where the command and the outbox share a database connection. Keep a full seed for tests of the seed itself. An HTTP status-mapping test should need only the actor and records that trigger that response.

Most service integration tests check business rules, not SQL. This estimate comes from reading the code. It is not measured, and the inventory in B2 confirms it file by file.

| Kind of test (domain-service, 91 integration files, about 733 cases) | Files | Cases |
| --- | --- | --- |
| Business rules run through PGlite: they could use a fake | 43 | about 50% |
| Mixed: mostly business rules, with a few SQL-specific cases | 9 | about 16% |
| Authorization scope compiled to SQL | 25 | about 21% |
| Genuine SQL or composition: cron, journal, imports, outbox, durable work | 14 | about 13% |

The same scenario is often asserted in several layers:

- **Invitation target already linked:** checked in a service test and again in a sequential native test that adds nothing native.
- **Payment allocation (60k/40k/120k):** checked in two service files and a native file.
- **School notification settings:** checked in a service test and an HTTP test.
- **Rollback after a failed save:** two separate failure-injection harnesses.
- **Tenant scope before pagination, and rollback of a mixed batch:** checked in five layers.

## Local implementations and shared contracts

Publish the fake through the port owner's testing entry point where one exists, such as `@edaya/core/testing`. Instantiate it per test so cases can run independently and in any order. Store enough state to reproduce caller-visible behavior, such as a second read, a duplicate write, or an operation scoped to another school. Allow a test to trigger a failure the caller handles. A no-op is sufficient only when the caller relies on no observable effect.

Write contract cases once. Each implementation supplies a factory, isolated fixtures, cleanup, and any observation needed to verify an effect. For a notification, the same case can assert one queued delivery using the fake's recorded intents or the real adaptor's persisted outbox. Keep those observation details out of the assertions. Optional port capabilities have explicit cases for the implementations that claim them. Keep provider internals and SQL mechanics in adaptor-specific tests.

Classify tests by the dependency they actually exercise. The existing API in-memory runtime starts PGlite and applies migrations. It remains useful for SQL integration. Application tests that need a school repository should inject a local implementation directly. A mocked provider response can cover timeout or rejection handling. Record an external integration as verified only when its production connection mechanism has been exercised. [In-memory API runtime](../../apps/api/src/runtime/in-memory/build-runtime.ts)

Two gaps block this today:

- **Repository fakes reject scoped access.** Services read and write through `forAccess` and `assertAccess`, and only the SQL compiler evaluates an access scope. The two in-memory stores both throw on scoped access, which is why business-rule tests start PGlite.
- **Transaction-related ports have no fake.** Atomic execution, the command journal and durable work have no local implementation.

The only repository contract runs against the in-memory store and has never run against Postgres. [Scope compiler](../../package/adaptor-postgres/src/lib/resource-access-scope.ts) · [In-memory store](../../package/domain-core/tests/support/in-memory-store.ts) · [Base repository contract](../../package/domain-core/tests/contracts/repositories/base-repository-contract.ts)

## Configuration across environments

| Owner | Required checks |
| --- | --- |
| Adaptor | Construct each supported mode with valid inputs. Check defaults, missing inputs, incompatible combinations, and unsupported modes. An explicitly selected provider with incomplete settings must fail with an actionable error before serving work. |
| Backend composition | Load the actual tracked local, staging, and production profiles through the normal loader with isolated test secrets and stand-in bindings. Assert the selected implementation for each port. Exercise programmatic test wiring separately and verify it selects the local fakes. |
| Deployment | Use a targeted smoke check for properties that exist only in the deployed environment, such as permission to use a Worker binding. Use designated test resources for checks with external effects. |

Email is a concrete acceptance case. The tracked staging and production profiles select Cloudflare email. Both profile tests must select the Worker transport and detect a missing `EMAIL` binding. The local REST mode requires an account ID and token. The local log mode runs offline. Reject `smtp` during configuration validation while the implementation is unavailable. The two Worker profiles can share the adaptor's integration suite while each gets its own wiring assertion. [API configuration](../reference/api-configuration.md) · [Current email selection](../../apps/api/src/runtime/shared/adapters/email-transport.ts)

## Track A — faster infrastructure, same tests

Track A comes first. It changes how fixtures and runners work, never what a test asserts.

1. **Measure.** Keep per-file timings for every lane, including native, whose JUnit report is deleted with its temporary cluster today. Run once with `EDAYA_TEST_POOL_METRICS=true` to separate migration time from per-test reset time. Record the stage reports, test counts and merged coverage as the baseline. Use pinned Bun 1.3.14, as CI does: local development currently runs a newer Bun.
2. **Migrate once per run.**
   - **PGlite:** build one migrated database per process, then use `clone()` or `loadDataDir` for each pool instance, repository database, in-memory API runtime and notification test runtime. PGlite 0.4.6 provides both.
   - **Native PostgreSQL:** migrate one template database, then create each test database with `CREATE DATABASE … TEMPLATE`.
   - **Exceptions:** migration, cutover, initialization and shutdown tests keep fresh constructors.
3. **Snapshot the light seed.** Seed once, then clone that snapshot for route tests that currently build a runtime and seed it per test, and for the shared light-school fixtures.
4. **Run API integration in one process.** API integration starts one process per file to release PGlite memory. Smaller cloned databases should allow a single run, or a few batches if memory still requires it.
5. **Add bounded parallelism.**
   - **Across packages:** run the independent package integration commands within a group two to four at a time.
   - **Across files:** use file-level parallelism where Bun 1.3.14 supports it.
   - **Native isolation:** native files then use their own database cloned from the template, instead of sharing `postgres` and separating tests by ID prefix.
6. **Treat the native cluster as disposable.**
   - Start it with `fsync=off`, `synchronous_commit=off` and `full_page_writes=off`.
   - Run `initdb` once per group rather than once each for the seed and native slices.
   - Open fixture connection pools once per file.
7. **Reduce reset cost if it dominates.** Each pooled test currently truncates every table and runs `CHECKPOINT`. If step 1 shows that reset dominates, try checkpointing only before shutdown, or truncating only the tables a test wrote.
8. **Rebalance the groups.** Use the step 1 timings so that no group dominates the CI wall time. Add a fourth group only if rebalancing is not enough.

[Native runner](../../tooling/integration-tests/src/native/run.ts) · [Pooled databases](../../package/adaptor-postgres/tests/support/pooled-database.ts) · [Route harness](../../apps/api/tests/support/core-route-harness.ts)

## Track B — move assertions to their owner

1. **Fakes for scoped access and transactions.**
   - Merge the two in-memory stores into one fake, published from the port owner's testing entry point.
   - Add an in-memory evaluator for `forAccess` and `assertAccess`, plus fakes for atomic execution, the command journal and durable work.
   - Run the base repository contract against both the fake and Postgres.
   - Build a scope contract from the existing PGlite authorization policy cases, and run it against the fake evaluator and the SQL compiler.
2. **Notification pilot.** The recording gateway accepts an enqueue after cancellation with the same school and key. The SQL adaptor retains the cancelled row and ignores that duplicate. Confirm the intended behavior with the reminder use case, then express it once and run it against both implementations. Include duplicate enqueue within one school and reuse of the same key across schools. Move recipient and workflow variations to local tests. Keep native PostgreSQL coverage for rollback with the business write and lease recovery across workers, and keep one representative commit-to-dispatch check. [Existing fake expectation](../../package/domain-service/tests/notifications/notification-gateway-adapters.test.ts) · [Reminder caller](../../package/domain-service/src/capabilities/notifications/triggers/calendar-event-reminder.ts) · [SQL job store](../../package/adaptor-notify/src/store/queries.ts) · [Native notification outbox tests](../../tooling/integration-tests/src/native/notification-outbox.test.ts)
3. **Business-rule tests.**
   - **Unit lane on fakes:** move the business-rule files there, starting with student workflows, entity save and delete gates, and student accounting.
   - **Mixed files:** split them. Only their SQL-specific cases stay in integration.
   - **Rename now:** notification template rendering never uses a database, so it can drop its integration suffix immediately.
4. **Remove duplicates.** For each duplicated scenario listed above, keep the lowest layer that can see the branch.
   - **Native tests:** keep only concurrent and cross-connection cases.
   - **Failure injection:** merge the two harnesses into one.
   - **Ledger:** record every deletion in the ledger. [Finance concurrency](../../tooling/integration-tests/src/native/finance-concurrency.test.ts) · [Tenant count](../../tooling/integration-tests/src/native/tenant-count.test.ts)
5. **Authorization-scope tests.** Move them only after the scope contract passes on both implementations.

## Qualification and reporting

- **Entry points.** Use the existing `bun run test` and `bun run test:integration` entry points, and run `bun run repo ci qualify staging`.
- **Selectors and the unit guard.** Package composition and external-service tests keep the `*.integration.test.ts` suffix. Keep the unit guard active, and register moved tests in the existing selectors so each runs once.
- **Credentialed provider checks.** Name the protected job or staging check that runs them, and make missing credentials visible as an unverified edge. [CI selection and qualification](../reference/ci-setup.md)
- **One step per change set.** Land each Track A step and each Track B move as a separate change. Report:
  - stage times before and after, under the same cache conditions and Bun version;
  - the test counts;
  - the coverage difference;
  - the assertion ledger.

The pilot is ready to repeat when:

- the moved business scenarios run offline;
- both notification implementations pass the same contract;
- each supported profile selects its intended adaptor;
- the native transaction and dispatch checks pass;
- qualification meets the budget with no coverage loss.

Use that evidence to choose the next port. The stale `describeMatrix` references in the [unit coverage guide](../reference/unit-test-coverage.md) should be corrected separately.
