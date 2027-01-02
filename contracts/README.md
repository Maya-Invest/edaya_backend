# API contract and test coverage

The API supports the existing Admin and Staff web applications and Teacher and Guardian mobile applications. The [OpenAPI document](openapi.json) defines methods, paths, response shapes and error codes. The [workflow index](workflows.json) groups the operations by user activity. The [review](operation-review.json) records the remaining operations and the two expected curriculum rejections.

The [WhatsApp callback contract](whatsapp.openapi.yaml) supplements the frozen client schema for the two provider-only routes. The Phase 0 capture retains their historical 404 responses. The candidate fixture lacks callback credentials and requires 503 for both probes. The [signed callback suite](../tooling/cloudflare/whatsapp-test.mjs) exercises the configured route. No generated client calls this webhook.

The [school additions](school.openapi.yaml) supplement the frozen client schema with optional fields on existing commands. They add no route.

## What the checks exercise

The [Phase 0 baseline](cutover/README.md) freezes the API for the ten-object cutover. Run `cargo xtask cutover` to compare the current implementation against the original HTTP behavior and benchmark results. Keep the original fixtures intact throughout the cutover.

Run `cargo xtask verify` for dependency direction, catalog integrity, the permission enum and owner grants, schema validation and coverage accounting. Run `cargo test --locked --workspace --features staging-seed,local-fixtures` to execute the native tests. Use `cargo xtask staging dry-run` to exercise the packaged staging Worker on loopback.

| Coverage | Evidence |
| --- | --- |
| 674 operations | [Shared HTTP dispatch](../testing/backend/tests/dispatch.rs) exercises the School and Platform handlers on both SQLite drivers. The 1,908 synthetic requests include successful calls, denials, conflicts and repeated requests. |
| 50 operations | [Adapter index](adapter-operations.json) identifies the Rust suites for authentication, files, imports, onboarding, messaging, owner actions and support. These cases cross service or runtime boundaries. |
| 9 additional operations | [SQLite tests](../testing/backend/tests/sqlite/) cover linking actor subjects and reading report modules and document issuances. |
| 53 reviewed operations | 51 have other consumers or no client calls in the reviewed inventory. Both direct class-subject removal attempts must return HTTP 409 with `CLASS_SUBJECT_MANAGED_BY_SUBJECT`. |

The first three rows account for 733 operations across 58 workflows. [Response fixtures](../testing/backend/fixtures/contracts/responses.jsonl) contain 724 successful examples and the two expected rejections. The verifier checks applicable JSON schemas and handles redirects and binary transfers separately. Examples describe the wire contract. The native suites, shared behavioral tests, Worker tests and [client runs](../README.md#full-client-integration) execute code. They do not establish live provider delivery, hosted performance or hosted PDF appearance.

## Shared behavioral tests

Run `cargo xtask behavior` after [installing the Worker tools](../README.md#development). The [runner](../tooling/xtask/src/behavior.rs) discovers one inventory from Rust test binaries. Every case must pass with unchanged inputs and assertions on native SQLite and local Miniflare. CI runs this check before packaging a release and records the comparison in the build evidence.

| Where the case starts | Native SQLite | Miniflare |
| --- | --- | --- |
| [Journeys](../testing/application/tests/behavior.rs) | The [native driver](../testing/application/tests/behavior/native.rs) calls real use cases directly. | The [Worker driver](../testing/application/tests/behavior/worker.rs) drives the fixture build of the ten-object Worker through authenticated requests, object calls and a local R2 bucket. |
| [Application workflows](../testing/application/tests/) and [repository scenarios](../testing/backend/tests/sqlite/) | Rust runs the case against SQLite connections and transactions. | The same case body runs as Wasm inside a fresh [test-only Durable Object](../tooling/cloudflare/foundation-worker.mjs) using the production SQL driver and synchronous storage transactions. |
| [Dispatch snapshots](../testing/backend/tests/dispatch.rs) | Each handler runs inside a transaction that is rolled back. | The same [replay](../testing/backend/tests/contracts/replay.rs) checks all 1,908 responses, including exact fields, array order and error codes. |

The [foundation harness](../testing/foundation/src/lib.rs) is separate from the deployable Worker. Cases that need multiple logical stores use separate native connections and namespace colliding schema objects within a single test object in Miniflare. Those cases exercise business rules and local commits. The journey tests cover actual object boundaries, lost replies, process restarts, concurrent requests and authenticated routing. Provider responses and clocks can be controlled. Expected trigger errors exercise real rollback.

### Adding a case

* For a journey, write one `#[test]` using `scenario` or `with_fixture`. Return stable business outcomes. Assert relationships involving generated IDs and timestamps in the case. Supply new transport operations in both drivers.
* For a workflow, use `#[edaya_foundation::scenario]` in an existing shared module. The [attribute](../testing/scenario/src/lib.rs) exposes the same Rust function to libtest and Wasm. Give it a unique function name. Use `edaya_foundation::atomic` for local writes and `observe` for extra deterministic evidence. Keep assertions and business decisions out of drivers. Never include credentials or raw tokens in reports.
* A new shared test target must appear in the runner's `TARGETS` and in the Wasm module list. Feature-only seed tests, query plans, migrations and [partition reconstruction](../testing/backend/tests/contracts.rs) stay separate.

A failed assertion, missing or extra scenario, ignored test without a report, or different stable outcome fails the comparison. Inspect `.local/behavior/native.json` and `.local/behavior/miniflare.json` for individual results. Journeys report business values. Foundation cases report their assertions passing, transaction outcomes when applicable and any explicit observations. The [student history regression](../testing/backend/tests/sqlite/timetable.rs) checks that a stale class from another year cannot redirect a guardian's history request.

## Native line coverage

Install `rustup component add llvm-tools-preview` for the active Rust toolchain. The [coverage runner](../tooling/xtask/src/coverage.rs) can also use matching LLVM tools in `LLVM_TOOLS_DIR`, Homebrew or `PATH`. Run from the workspace root.

```sh
cargo xtask coverage
```

The primary shared gate is behavioral agreement. The separate native coverage gate applies to all native tests together. Each of `application`, `core/identity`, `core/platform`, `core/school` and `kernel` must cover at least 90% of its executable lines. The runner compares integer counts before rounding. Use `cargo xtask coverage --report-only` while exploring gaps. That option still fails on broken tests or missing measurements.

* Open `.local/coverage/index.html` to see lines missed by all tests, lines covered by native tests alone, and lines reached by shared scenarios on SQLite.
* Inspect `.local/coverage/summary.json` for per-crate and per-group counts, uncovered line numbers, the gate status and the exact `sharedCases` inventory.
* Both measurements use the same LLVM line inventory from the locked, all-feature native workspace test binaries. The full suite includes the shared scenarios. The separate shared run measures their contribution in isolation. Miniflare provides behavioral evidence and does not contribute line hits.
* The report includes executable source under `crates/*/src`, excluding test modules. Adapter coverage is informational. The Worker, test harnesses, tooling and dependencies are outside the gate.

### Definition of done

1. Each scenario checks an observable business outcome, such as who can read a record, which writes survive a failure, or whether a retry duplicates a charge. Exercise portable behaviors through the shared suite. Keep platform-only tests focused on the adapter or runtime guarantee being verified.
2. Run `cargo xtask check` and `cargo xtask coverage`. Review the remaining gaps by business impact. Keep the per-crate thresholds and source inventory intact.
3. Run `cargo xtask behavior` and check the matching result hashes in `.local/behavior/comparison.json`. Its `cases` list should equal `sharedCases` in the coverage report.
4. During the ten-object cutover, run `cargo xtask cutover --parity`. It also builds the pinned reference Worker, checks the same entry-point journeys against it, exercises partition, annual and delivery flows, and compares the 71 frozen HTTP responses. The reference revision and both Worker digests are recorded in `.local/hexagonal/parity.json`.

## Maintaining fixtures

- After the cutover, coordinate intentional API revisions across the contract, workflow index, [client inventory](client-operations.json), review and affected tests. Review changes to `checksums.json` explicitly. Keep the catalogs in `data/catalogs/` independent of client source trees.
- Use synthetic accounts, opaque test identifiers and isolated schools. Never capture production requests, exports, mailbox files or access tokens.
- Each [dispatch fixture](../testing/backend/fixtures/contracts/dispatch.jsonl) database header starts a separate SQLite database. A `changes` entry maps a table to two arrays of removed and inserted rows, in that order. Changes describe the state before the next request. `initialize` describes a lazily provisioned school. Apply preconditions, execute the handler at the given millisecond timestamp, check status and response, and roll back. The transaction isolates cases. Separate SQLite tests verify committed effects, retry safety and atomicity.
- Expected values match recursively, including key sets and array order. `$text` represents nonempty variable strings such as timestamps, generated IDs and encrypted values. `$keyPrefix` matches an issued integration key prefix. Use explicit values for business rules and rejection codes.
- For a new workflow, add a Rust assertion and record the relevant response example. Extend the native requests for direct handler cases or document the relevant integration tests in the adapter index. If a schema changes, update generated clients using each client's established process.

Historical comparisons and their reports remain in Git at `9e203fc`. For example, run `git show 9e203fc:compatibility/STATUS.md` or `git show 9e203fc:performance/README.md`.
