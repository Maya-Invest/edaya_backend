# Comparing the two APIs

The [local report](../performance/index.html) compares the staff webapp, the two Dart application clients and the underlying HTTP operations. Open it directly in a browser. The [numeric results](../performance/summary.json) include failures, payload sizes, per-block medians and response counts. [Compressed measurements](../performance/evidence.json.gz) contain the observations used to rebuild both files.

## Reproducing a run

Run these commands from the Rust repository. The comparison tools are optional and never imported by the deployed Worker.

- Use Node 22, Bun, Python 3, the Rust fixture build prerequisites, and a Dart SDK compatible with the mobile checkout. Install the Rust repository's locked JS dependencies and the clients' usual dependencies first. Playwright needs its Chromium binary, and the mobile workspace needs its generated API and package configuration.
- By default the sibling checkouts are named `edaya_backend`, `edaya_frontend` and `edaya_mobile`. Override their locations with absolute paths in EDAYA_REFERENCE_ROOT, EDAYA_FRONTEND_ROOT and EDAYA_MOBILE_ROOT. Set DART_BIN to the Dart executable if needed.
- Run **bun run benchmark:local** to build the Worker and one webapp snapshot, start the fixtures, measure the clients, exercise the API and refresh the report. The runner needs loopback ports 14173 and 14981–14983. Use **bun run benchmark:local --reuse-builds** only when the existing fixture binary and web build match your source.
- Run **bun run benchmark:report** to rebuild the report offline from the compressed measurements. **bun run benchmark:test** checks the calculation and content guards.

The launcher starts V1's own test API with isolated PGlite databases and a loopback file server. It runs the V1 demo-ci seeder through HTTP, using a private fixture mailbox and skipping photo and attachment uploads. The Miniflare test Worker uses the Rust repository's own demo-ci fixture. Its delivery adapter cannot send external requests. Each server handles its own authentication. The test signs into synthetic accounts using captured OTPs outside the timed loops. All writes target disposable fixtures. The launcher removes their databases, mailboxes and temporary client session files on normal shutdown. Keep the ignored .local directory private.

## Workloads

| Layer | What the timer includes |
| --- | --- |
| Staff | Chromium navigation, session and school context, the page's data response, visible page-specific text and two animation frames. The first dashboard uses a clean context with an existing session cookie. Each later route is a full navigation with the same browser cache. One unmeasured round preloads the local asset server. |
| Teacher | The mobile package's SchoolClient opens the assignment catalog, six-student roster and two-day timetable in sequence. |
| Guardian | The same package opens child selection, one child's home feed and timetable. The Dart VM and persistent HTTP client are warm after two discarded rounds. |
| API | Node Fetch starts after the body is serialized and stops after reading the full response. HTTP status and operation-specific content checks run outside the timer. The profile edit alternates phone values. |
| Mixed reads | Two closed-loop blocks in opposite order at each concurrency. Each block sends an identical sequence for both backends. The level is a ceiling on in-flight HTTP requests using three accounts in a single school. |
| Directory growth | After the client and load tests, register synthetic students individually through the API. Require the expected total from each directory. Repeat the same first-page and filtered query checks. Additional students have no enrollment, grades or payment history. |

WEB_PAIRS, MOBILE_PAIRS and API_SAMPLES control repetitions. API_SAMPLES rounds up to ten equal blocks, or four for runs with fewer than 40 samples. SCHOOL_SIZES is a comma-separated increasing series starting at 30 with an upper bound of 10000. Larger runs can take significant time. Keep the machine idle, repeat on the same hardware and preserve each evidence file for cross-run comparisons.

The server order reverses each round. p50 uses the median, averaging the middle pair when needed. p95 and p99 use the nearest ranks of successful samples. A short series can have its maximum as p95. p99 is shown only with at least 100 successful samples. Rate is total successes divided by the sum of the block wall times. Per-request latency includes queueing. Failed calls consume time and are reported separately. Raw HTTP rows record operation, milliseconds, result, decoded bytes and a selected response cardinality. Each browser and Dart row includes the paired round number. An HTTP content check checks selected result counts and access. Full contract tests run separately.

CPU time is the change in cumulative process-tree CPU from ps divided by attempts. The memory observation is the larger resident set at the ends of the two blocks. Both include local runtime overhead and background work. The Worker path includes a local HTTP bridge, while V1 includes Bun and its embedded database. These numbers cannot establish Cloudflare charges, hosted database costs or service capacity.

## Optional staging check

Only use an authorized pair of staging deployments with the demo-ci fixtures. Set EDAYA_BENCH_STAGING_FILE to a private JSON file outside the repository. It must have ts and rust objects, each containing staff, teacher and guardian objects. Every actor record needs base, accessToken, kind, actorId, schoolId and year. The origins are restricted to https://staging.api.edayaplus.com and https://staging.api-rs.edayaplus.com. Use the respective short-lived tokens for the Cocody school, year 2025-ci. No renewal credentials are needed.

**bun run benchmark:staging** runs a bounded sequential read-only API check. It skips test OTP routes, mutations, seeding, concurrency, resizing and clients. Results stay under .local/bench/staging-report. This path does not deploy either service.
