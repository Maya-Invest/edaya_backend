# Phase 0 · Three-object compatibility baseline

The reference Worker used Identity, Platform and School. Phase 0 records the behavior that later changes must preserve. The [manifest](phase0.json) identifies the starting commit, the 14 staged blobs present during capture, pinned inputs, fixture Worker hashes and the workload. The commit alone omits those staged changes. No production or staging data was used.

## Running a comparison

Use the [backend prerequisites](../../README.md#development) from the repository root. The local Worker listens on `127.0.0.1:14989`. Its mailbox, providers and databases are isolated. The cutover commands take no host, credential or staging override.

| Command | What it checks |
| --- | --- |
| `cargo xtask verify` | Check the contract, fixture hashes, workflow evidence and unique method/path inventory. No Worker required. This runs in CI quality checks. |
| `cargo xtask cutover --http-only` | Validate Phase 0 pins, build the fixture Worker, exercise private bindings and replay the 71 HTTP cases. The CI build runs this before building the release separately. |
| `cargo xtask cutover` | Run verification, all native backend integration suites, the fixture HTTP comparison and a fresh benchmark with the frozen workload. |
| `cargo xtask cutover --reference` | Optionally repeat the HTTP and benchmark runs with the archived three-object Worker. Require all three local artifacts to match the pinned SHA-256 hashes before launch. |

The normal comparison works from source with the checked-in JSON expectations. The optional binary replay needs the original `index.js`, `index_bg.wasm` and `wrangler.staging.jsonc` in the ignored directory `.local/cutover/reference/`. That copy is specific to the capture machine. It contains the fixture modules and public binding configuration only. Keep it separate from release artifacts. A fresh clone can run the normal comparison without that directory.

Reports are local under `.local/cutover/candidate/` or `.local/cutover/replay/`. Compare `http.json` with the [HTTP expectations](http.json), then inspect `benchmark.json` and `comparison.json`. A failing check may stop before later reports are written. The commands never rewrite the checked-in baseline or the normal benchmark output.

## What is covered

- **Contract.** The [operation inventory](../../docs/durable-objects/operations.csv) covers 786 method/path pairs on 780 paths. Seven have no operation ID. The verifier checks the exact set and hashes the sorted evidence columns. Lead, package and family remain editable design decisions. Keep cells single-line and comma-free.
- **Routing evidence.** `resource_fields` lists identifier-shaped fields in the path, query and JSON request schemas, including nested objects, arrays and alternative request variants. It excludes `requestId`. A listed field can be optional or belong to a different variant. The column gives candidates for resource lookup. It grants no access and imposes no input requirements. Of 202 initial SchoolYear assignments, 50 mention `academicYearId` and 152 have other fields only. For example, attendance submission accepts a lesson or class occurrence. The class-only roster probe omits the year header.
- **Shared behavior.** The [dispatch suite](../../testing/backend/tests/dispatch.rs) replays 1,908 cases on native SQLite and Miniflare with synthetic database preconditions and fixed timestamps. These include 1,506 successful calls and 402 negative cases. The test compares status, exact response keys and ordered arrays with the existing explicit variable-field matchers. The SQLite tests separately check committed effects, permissions, replay, last-seat races, rollback and cross-year promotion. See [the coverage breakdown](../README.md).
- **HTTP behavior.** The [probe runner](../../tooling/xtask/src/cutover/probes.rs) signs in synthetic users. It checks all 53 reviewed operations plus 18 additional cases. Responses are grouped by identical expectations. Compare status, selected cache, authentication and CORS headers, ETag presence, error code where present and SHA-256 of canonical JSON. Object keys are sorted and array order is preserved. The generated JWKS key ID and public coordinates must be nonempty and are replaced by fixed placeholders. The live ETag is reused to verify 304, authorization before revalidation and invalidation after a write.
- **Committed effects.** Register a student with a fixed ID and time, replay the same request, change its payload using the same request ID, read the original student and check that the directory grew by exactly one. Also check class-only roster access for staff and a guardian, invalid JSON, CORS, the web login prerequisite `GET /reference`, native sign-out and reuse of the revoked session.

### Interpreting the reviewed operations

The `review_http_status` column records a specific probe, including unexpected or unavailable behavior. The five infrastructure requests use no actor. The other requests use a synthetic staff owner. Path placeholders use a missing ID. Write requests use an empty JSON object except the two offering removals, which target an existing synthetic offering.

| Observed status | Reviewed cases | Scope |
| --- | ---: | --- |
| 200 | 1 | Public JWKS |
| 409 | 2 | Direct and batch offering removal both return `CLASS_SUBJECT_MANAGED_BY_SUBJECT` |
| 404 | 50 | 46 operations absent from the client inventory, the root path, two WhatsApp callback requests and the internal guardian resolver |

These outcomes describe the tested payloads and local bindings. They do not establish behavior for a correctly signed provider callback or a private integration in another environment. Keep the current exposure unchanged. Treat any newly successful request as a compatibility change to investigate.

## Performance

The [reference run](benchmark.json) contains 2,340 measured requests across 24 blocks with zero errors. It uses 100 samples per [operation](../../testing/benchmarks/workloads.json), mixed reads at concurrency 1, 10, 50 and 100, and directory tests at 30 and 300 students. Setup and warm-up calls are excluded. The runner launches a fresh fixture after the HTTP probes. Local environment variables for the ordinary benchmark cannot change these inputs.

The comparison rejects different workloads, missing blocks and request failures. It reports p50, p95, p99 and successful requests per second, with percentage changes for each. A p95 increase above 10% flags a block for review. Repeat on the same machine and compare repeated reference runs before interpreting latency changes. Even identical Worker binaries show timing variation. Hosted capacity, provider delivery, real cookies and client integration remain separate [qualification steps](../../docs/durable-objects/README.md).

Keep the frozen fixtures and expected responses independent from new implementation tests. On a failure, inspect the example, request and response diff before changing code. Add extra scenarios separately so new tests cannot silently replace baseline evidence.
