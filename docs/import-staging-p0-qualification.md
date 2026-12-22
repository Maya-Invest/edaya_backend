# Cloudflare student import qualification after the P0 fixes

## Decision

**Passed the staging checks for the tested workload.** All nine batches finished within their time targets on one confirmation. All 616 concurrent dashboard and directory requests succeeded. The API and both frontends are unchanged.

The [previous qualification](import-staging-qualification.md) recorded 192 HTTP 500 responses in 657 concurrent reads and three manual recoveries across nine performance runs. A separate 5,000-row batch timed out. The first P0 build eliminated confirmation replays, but one directory read out of 664 combined requests failed before confirmation. Cloudflare recorded a partition dispatch exception. We added a single fallback for analytics transport failures and repeated the full matrix. Only the final build appears in the results below.

## Results on 22 December 2026

Each row covers three imports. The previous times include any manual recovery wait. Total time runs from creation through the final detail response. Server time measures the batch timestamps from confirmation to completion. Failure columns show failed requests divided by attempts.

| Students | Target s | Previous total s | Final total s | Median s | Server s | Dashboard failures | Directory failures |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1000 | 10 | 8.746–9.045 | 7.890–9.110 | 8.347 | 1.793–2.941 | 0/39 | 0/39 |
| 5000 | 45 | 29.527–43.322 | 20.849–22.786 | 21.963 | 15.328–16.211 | 0/83 | 0/83 |
| 10000 | 90 | 79.134–91.035 | 48.798–51.402 | 49.550 | 34.666–36.618 | 0/186 | 0/186 |

90 control requests ran before the imports, with 0 failures. Of 616 concurrent requests, 103 took over 500 ms. The slowest took 3.109 seconds. The third round accounted for 67 of those 103 slower reads. Its control requests also took longer, so the import alone may not explain the delay. Investigate those outliers and repeat at higher concurrency before expanding the rollout. This workload gives no reason to add broad authentication caching.

## What changed

- Confirmation retains the pre-commit recovery alarm. A successful commit immediately schedules another wake-up before notifications, covering slow writes that outlast the first alarm.
- During imports, analytics readers needing fresh data query the school directly. Existing leases still require invalidation before the school can commit a conflicting change. Normal subscriptions resume after the last running batch finishes.
- An analytics dispatch error or internal redirect can send a query to the school once. The school checks identity, policy, actor and permissions again. The router never replays writes or retries an explicit denial.

## Reliability checks

- Cancelling at 5,000 rows left 400 students committed and 4,600 rows cancelled. Counts stayed stable after another 3.1 seconds.
- Cloudflare retried an intentionally interrupted alarm once. The import produced 1,000 unique students.
- Repeating confirmation during processing and after completion produced 1,000 unique students and left the school count unchanged after the final replay.
- These three checks had 0 failed concurrent requests across 78 attempts and are separate from the performance runs.
- A local 5,000-row fault test suppressed the early alarm and forced directory dispatch errors. All 50 concurrent reads succeeded, and the dashboard and directory each returned 403 for an invalid actor. The backend routing suite separately verifies the authorized fallback response and the denial.

## Per-run observations

| Run | Students | Total s | Confirm call s | Dashboard p95 ms | Directory p95 ms | Slowest ms | School turns | Alarm CPU p95 ms | CPU max ms | SQL rows written | Wasm MiB |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 10000 | 48.798 | 2.369 | 773 | 796 | 2333 | 100 | 312 | 1046 | 203696 | 92.8 |
| 2 | 5000 | 21.963 | 1.420 | 660 | 660 | 1556 | 50 | 279 | 576 | 103696 | 108.8 |
| 3 | 1000 | 7.890 | 0.358 | 525 | 525 | 525 | 10 | 315 | 315 | 23696 | 108.8 |
| 4 | 10000 | 49.550 | 2.873 | 640 | 655 | 3109 | 100 | 296 | 1216 | 203696 | 108.8 |
| 5 | 5000 | 20.849 | 1.452 | 537 | 538 | 1045 | 50 | 319 | 522 | 103696 | 108.8 |
| 6 | 1000 | 8.347 | 0.670 | 460 | 460 | 460 | 10 | 361 | 361 | 23696 | 108.8 |
| 7 | 10000 | 51.402 | 2.468 | 738 | 736 | 2534 | 100 | 313 | 1071 | 203696 | 108.8 |
| 8 | 5000 | 22.786 | 1.549 | 1001 | 1002 | 1403 | 50 | 276 | 502 | 103696 | 108.8 |
| 9 | 1000 | 9.110 | 0.442 | 756 | 725 | 756 | 10 | 307 | 307 | 23696 | 108.8 |

CPU values come from Cloudflare alarm telemetry for the candidate Worker during each run. That includes alarms outside the school. The event data includes canceled alarms in runs 3 and 9. The School wrapper recorded no retries in any performance run. School turns and SQL counters come from the School alarm wrapper only. It counted 0 full-roster rows read in the measured windows. This excludes reads in other requests and does not measure the entire bill. The Wasm column shows sampled linear memory, which can stay allocated between requests. It excludes the JavaScript heap. Recheck memory with wider records and XLSX files.

## Scope and reproducibility

Rust release with `staging-seed` from the working tree based on `ccd40b0`. Wasm SHA-256 `83ab91628d1289222639ae8c06971119bbe40de8f6cb0f4863f486fa79785d90`. The frozen OpenAPI SHA-256 was `428f380c6191a93f0fa53c24f6bb64a735ac359cba4d5995fbf6bd63dd12cea4`.

A private Cloudflare queue consumer called the Worker through a service binding. It used isolated SQLite Durable Objects, R2 and a synthetic staff session. The test reset the same school to 30 students for each batch. It submitted two corrected CSV files split 60/40, validated, confirmed once, polled status every three seconds and fetched detail. Every completed performance run verified the increase in school count, distinct IDs, registration totals and 48 enrollments across four classes. The runner imposed a 150-second post-confirmation polling timeout and never replayed a stalled confirmation.

Two concurrent loops hit the same school's dashboard and first page of 30 students. Each waited 500 ms after receiving its previous response. This exercises a single staff session alongside imports. It excludes browser latency, file correction time, other schools, overlapping imports and sustained multi-user load.

The test used no public route. After cleanup, Cloudflare reported zero matching Workers, Durable Object namespaces, queues or R2 buckets. Shared staging remained at 100% on version `cc115db0-f1ec-46bf-8c58-308eeebe1517`. Production was untouched.
