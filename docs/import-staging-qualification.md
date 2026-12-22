# Cloudflare student import qualification

**Historical baseline.** This candidate could strand confirmed batches and disrupt other users at the same school. See the [P0 retest](import-staging-p0-qualification.md) for the current results.

## Evidence

The Rust staging release ran on private Cloudflare Workers with new SQLite Durable Object namespaces, synthetic staff and an isolated R2 bucket on 22 December 2026. The build came from the working tree at `ccd40b0` with the pending import changes. Its Wasm SHA-256 was `25d7aeccc8327ddf7033a082d81fb1ba0a68744aad1e48b58096d8fce62a90f1`. No public route, frontend change or API change was required.

The runner used a service binding, so timings exclude the browser network round trip. A reset restored the 30-student seed between batches. Two corrected CSV files split rows 60/40, with 48 placements across four classes. The runner polled status every three seconds and checked detail rows, distinct student IDs, enrollment totals and the change in the school count. Concurrent dashboard and student directory loops each waited 500 ms between responses and their next request.

The first school completed 1,000 students in 8.81 s. Its next batch of 5,000 was still entirely pending at the 240 s timeout. The fresh school ran the largest size first. For diagnostics, the runner could replay the original confirmation after three unchanged polls at zero progress. Every recovery counts against qualification. Time ranges include any recovery wait. The table below covers the nine fresh-school performance runs. It excludes both first-school attempts and the three separate reliability checks.

| Students | Completed samples | Needed replay | Total s | Confirm to completion s | Dashboard failures / attempts | Directory failures / attempts | Estimated metered USD |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1000 | 3 | 0 | 8.746–9.045 | 2.789–4.141 | 2/35 | 1/35 | 0.024 |
| 5000 | 3 | 1 | 29.527–43.322 | 22.869–36.886 | 19/102 | 25/101 | 0.106 |
| 10000 | 3 | 2 | 79.134–91.035 | 65.347–77.387 | 69/191 | 76/193 | 0.209–0.210 |

All nine fresh-school batches ultimately created the requested number of distinct students and 48 enrollments per batch. The 90 control reads before imports all succeeded. During imports, 192 of 657 reads returned HTTP 500. At 10,000 rows, successful dashboard reads had a per-run p95 of 1.39–1.54 s. The directory range was 0.99–2.38 s. Control samples were small, so treat their timings as context.

The comparison targets were 10, 45 and 90 seconds from batch creation through final detail for the three sizes. A completed batch alone cannot pass if it requires manual recovery or breaks concurrent reads.

## Why D matters

1. **Fix the wake-up race first.** The [School handler](../apps/cloudflare/src/runtime/school.rs) arms a recovery alarm before the write transaction. [Import operations](../crates/application/src/school.rs) request a 200 ms delay. The post-commit path does not guarantee a new wake-up for a running import. Large confirmations took longer than this delay. Stalled runs showed zero recorded import turns before replay. This is consistent with an early alarm consuming the wake-up. Verify with a delayed-commit regression test, ensure a wake-up after a successful commit, and retain crash recovery. Replaying confirmation was a test intervention. The client should never need to do this.
2. **Prioritize the read-side part of D.** Cloudflare captured repeated lease invalidations followed by dispatch failures and HTTP 500s. The [refresh loop](../apps/cloudflare/src/runtime/access.rs) gives up after three invalidations. [School imports](../apps/cloudflare/src/runtime/imports.rs) update the [school version and subscriptions](../crates/adapters/sqlite/src/partition/reference.rs) on each applied step. Reduce repeated roster transfers and provide a consistent committed snapshot while imports advance. Preserve authorization and revocation checks. Require zero failed reads in the next qualification.
3. **Defer broad authentication caching.** Synthetic account provisioning encountered intermittent identity partition errors and a sign-in cooldown. Investigate that separately. The concurrent failures have direct evidence of repeated invalidation, and this trial did not isolate an authentication CPU bottleneck.

## Recovery and duplicate prevention

- Cancellation left 200 students committed and 4,800 rows cancelled. The school count stayed stable after a further 3.1 seconds. The cancellation harness could replay confirmation if its first progress checks were empty.
- The harness interrupted one School alarm after work had started. Cloudflare retried it once, and all 1,000 students were created exactly once.
- Repeating confirmation during processing and again after completion yielded 1,000 distinct students, with no count increase on replay.

## Measurements

A and B identify the two separate deployments. B numbers identify the order on the fresh school. Rows marked cancel, fault and replay are reliability checks. They are excluded from the comparison above. Turn and gap columns show p95 milliseconds across sampled School alarms, measured with the Worker clock. Gap includes scheduling and contention. The Wasm column reports observed linear memory, which a warm isolate can retain from an earlier run. It excludes JavaScript heap memory.

| Run | Check | Submitted | Created | Recovery replays | Total s | Turns | Turn p95 | Gap p95 | SQL reads | Roster reads | SQL writes | Wasm MiB |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| A1 | perf | 1000 | 1000 | 0 | 8.812 | 10 | 79 | 973 | 47017 | 0 | 23796 | 15.3 |
| B1 | perf | 10000 | 10000 | 1 | 91.035 | 176 | 375 | 1206 | 778613 | 201564 | 208939 | 92.8 |
| B2 | perf | 5000 | 5000 | 1 | 43.322 | 75 | 312 | 1120 | 248150 | 30481 | 105871 | 108.8 |
| B3 | perf | 1000 | 1000 | 0 | 9.045 | 15 | 356 | 337 | 51181 | 1866 | 24170 | 108.8 |
| B4 | perf | 10000 | 10000 | 1 | 83.094 | 155 | 328 | 1290 | 606164 | 149856 | 208139 | 108.8 |
| B5 | perf | 5000 | 5000 | 0 | 33.108 | 84 | 375 | 422 | 243931 | 40417 | 105991 | 108.8 |
| B6 | perf | 1000 | 1000 | 0 | 8.910 | 14 | 161 | 411 | 51366 | 0 | 23996 | 108.8 |
| B7 | perf | 10000 | 10000 | 0 | 79.134 | 180 | 360 | 1119 | 610458 | 123964 | 208192 | 108.8 |
| B8 | perf | 5000 | 5000 | 0 | 29.527 | 82 | 373 | 473 | 200393 | 4861 | 105358 | 108.8 |
| B9 | perf | 1000 | 1000 | 0 | 8.746 | 14 | 255 | 410 | 51784 | 0 | 24073 | 108.8 |
| B10 | cancel | 5000 | 200 | 0 | 14.259 | 2 | 67 | 71 | 6842 | 0 | 4220 | 108.8 |
| B11 | fault | 1000 | 1000 | 0 | 10.153 | 10 | 94 | 3548 | 47281 | 0 | 23960 | 108.8 |
| B12 | replay | 1000 | 1000 | 0 | 6.114 | 12 | 148 | 723 | 47387 | 0 | 23963 | 108.8 |

Cloudflare alarm logs across the three 10,000-student runs showed p95 CPU times of 279, 301 and 306 ms. The maximum recorded CPU time was 1,198 ms. Those logs cover the isolated Worker’s alarm invocations, which include other object classes. The School wrapper recorded p95 gaps of 1.12–1.29 s between work turns for those batches. The observed Wasm high-water mark was 108.8 MiB. The trial does not establish total memory headroom. At this size, the roster snapshot query accounted for approximately 20–26% of the SQL reads sampled in School work windows.

The SQL counters cover instrumented School alarm windows only. Roster reads are a subset identified by the roster snapshot query. Concurrent work can overlap those windows. Estimates apply [Durable Objects overage rates](https://developers.cloudflare.com/durable-objects/platform/pricing/) of $1 per million written rows and $0.001 per million read rows plus two [R2 Standard puts](https://developers.cloudflare.com/r2/pricing/) at $4.50 per million. They exclude included allowances, other objects, non-alarm SQL, compute, storage and retries outside the measured windows. They are partial variable-cost estimates. Exact per-import billing was unavailable.
