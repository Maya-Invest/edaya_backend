# API contract and test coverage

The API supports the existing Admin and Staff web applications and Teacher and Guardian mobile applications. The [OpenAPI document](openapi.json) defines methods, paths, response shapes and error codes. The [workflow index](workflows.json) groups the operations by user activity. The [review](operation-review.json) records the remaining operations and the two expected curriculum rejections.

## What the checks exercise

The [Phase 0 baseline](cutover/README.md) freezes the API for the ten-object cutover. Run `cargo xtask cutover` to compare the current implementation against the original HTTP behavior and benchmark results. Keep the original fixtures intact throughout the cutover.

Run `cargo xtask verify` for dependency direction, catalog integrity, the permission enum and owner grants, schema validation and coverage accounting. Run `cargo test --locked --workspace --features staging-seed,local-fixtures` to execute the native tests. Use `cargo xtask staging dry-run` to exercise the packaged staging Worker on loopback.

| Coverage | Evidence |
| --- | --- |
| 674 operations | [Native HTTP dispatch](../testing/backend/tests/contracts.rs) checks real School and Platform handlers against in-memory SQLite. The 1,908 synthetic requests include successful calls, denials, conflicts and repeated requests. |
| 50 operations | [Adapter index](adapter-operations.json) identifies the Rust suites for authentication, files, imports, onboarding, messaging, owner actions and support. These cases cross service or runtime boundaries. |
| 9 additional operations | [SQLite tests](../testing/backend/tests/sqlite/) cover linking actor subjects and reading report modules and document issuances. |
| 53 reviewed operations | 51 have other consumers or no client calls in the reviewed inventory. Both direct class-subject removal attempts must return HTTP 409 with `CLASS_SUBJECT_MANAGED_BY_SUBJECT`. |

The first three rows account for 733 operations across 58 workflows. [Response fixtures](../testing/backend/fixtures/contracts/responses.jsonl) contain 724 successful examples and the two expected rejections. The verifier checks applicable JSON schemas and handles redirects and binary transfers separately. Examples describe the wire contract. Only the native suites, Worker smoke tests and [client runs](../README.md#full-client-integration) execute code. They do not establish live provider delivery, hosted performance or hosted PDF appearance.

## Maintaining fixtures

- After the cutover, coordinate intentional API revisions across the contract, workflow index, [client inventory](client-operations.json), review and affected tests. Review changes to `checksums.json` explicitly. Keep the catalogs in `data/catalogs/` independent of client source trees.
- Use synthetic accounts, opaque test identifiers and isolated schools. Never capture production requests, exports, mailbox files or access tokens.
- Each [dispatch fixture](../testing/backend/fixtures/contracts/dispatch.jsonl) database header starts a separate SQLite database. A `changes` entry maps a table to two arrays of removed and inserted rows, in that order. Changes describe the state before the next request. `initialize` describes a lazily provisioned school. Apply preconditions, execute the handler at the given millisecond timestamp, check status and response, and roll back. The transaction isolates cases. Separate SQLite tests verify committed effects, retry safety and atomicity.
- Expected values match recursively, including key sets and array order. `$text` represents nonempty variable strings such as timestamps, generated IDs and encrypted values. `$keyPrefix` matches an issued integration key prefix. Use explicit values for business rules and rejection codes.
- For a new workflow, add a Rust assertion and record the relevant response example. Extend the native requests for direct handler cases or document the relevant integration tests in the adapter index. If a schema changes, update generated clients using each client's established process.

Historical comparisons and their reports remain in Git at `9e203fc`. For example, run `git show 9e203fc:compatibility/STATUS.md` or `git show 9e203fc:performance/README.md`.
