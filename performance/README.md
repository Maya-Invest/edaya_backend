# EDaya local performance comparison

**December 12, 2026** · [Interactive report](index.html) · [Summary data](summary.json) · [Run guide](../benchmarks/README.md)

**The Rust backend is a strong candidate for a controlled staging trial.** Its biggest advantages in this run were the family and classroom reads and the staff dashboard. The webapp also shows why a faster endpoint alone cannot predict the experience of opening a page.

## What people waited for

The first five rows measure a full page navigation through visible school data in Chromium. The last two measure a three-call journey with the mobile apps’ Dart client. Each pair used the same school and role. Lower times are better.

| Task | V1 median | Rust median | Rust change | Rust faster in paired runs |
| --- | ---: | ---: | ---: | ---: |
| First dashboard | 1,335 ms | 812 ms | −39% | 10 of 10 |
| Students | 688 ms | 431 ms | −37% | 8 of 10 |
| Teachers | 342 ms | 375 ms | +10% | 4 of 10 |
| Guardians | 447 ms | 341 ms | −24% | 6 of 10 |
| Return to dashboard | 718 ms | 300 ms | −58% | 9 of 10 |
| Teacher mobile client | 394 ms | 61 ms | −84% | 40 of 40 |
| Guardian mobile client | 729 ms | 55 ms | −92% | 40 of 40 |

All 100 browser navigations and 160 Dart journeys passed. The first dashboard used a fresh browser context with sign-in cookies. The return visit could reuse static assets. Browser p95 is the slowest observation with ten samples. Rust had slower worst cases on the teachers and guardians pages, so the guardians median alone is weak evidence of an improvement.

## Which calls explain the difference

Each of 18 authenticated operations ran 100 times against each backend. All 3,600 measured calls passed. Rust had the lower median on 14 operations. The combined median was 44.7 ms for V1 and 10.4 ms for Rust. Combined p95 was 348.8 ms and 26.8 ms, respectively. Equal sampling of operations is a synthetic mix. A live traffic distribution will have different weights.

| Operation | V1 p50 | Rust p50 | V1 p95 | Rust p95 |
| --- | ---: | ---: | ---: | ---: |
| Session restoration | 4.2 | 10.8 | 33.5 | 31.4 |
| Access token | 4.2 | 9.3 | 16.5 | 20.8 |
| Dashboard overview | 165.6 | 10.9 | 437.4 | 30.2 |
| Student directory | 112.8 | 12.1 | 270.1 | 23.5 |
| Teacher directory | 22.1 | 9.1 | 140.4 | 19.8 |
| Family home | 335.1 | 9.9 | 1,059.9 | 23.2 |
| Teacher profile edit | 32.2 | 11.4 | 100.4 | 32.1 |

All API times are milliseconds. The teachers endpoint was faster on Rust in every paired block, yet the full teachers page was slower at the median. The next investigation should capture the browser network waterfall and rendering trace for session, permissions, school context and directory display. V1 had faster median session, token, profile and permission calls. Repeat those with the deployed Worker to separate the local Node bridge from application work.

## Short bursts against one school

Each level used the same eight reads with up to the indicated number of requests in flight. The two blocks at each level ran in opposite order. All 1,856 mixed requests succeeded.

| In flight | V1 requests/s | Rust requests/s | V1 p95 | Rust p95 |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 16.4 | 96.0 | 133 ms | 16 ms |
| 10 | 18.7 | 170.7 | 1,001 ms | 198 ms |
| 50 | 17.0 | 152.1 | 3,635 ms | 346 ms |
| 100 | 20.0 | 214.6 | 7,181 ms | 531 ms |

At 100 in flight, Rust delivered 10.7 times the successful requests per second. The two Rust blocks together lasted under two seconds, so this is a burst result. The test used three accounts. Sustained capacity and simultaneous user counts remain open questions.

At this level, estimated CPU time per attempt was 37.5 ms for V1 and 5.4 ms for Rust. The larger of two end-of-block process-tree memory readings was 747 MiB for V1 and 259 MiB for Rust. These figures include local infrastructure. They cannot predict cloud billing or production memory consumption.

## Increasing directory size

Both APIs accepted 270 new student registrations each. Median registration took 63.0 ms on V1 and 12.9 ms on Rust. All 160 follow-up and baseline reads returned the expected totals. These are separate samples from the main API series.

| Median latency | V1 at 30 | V1 at 300 | Rust at 30 | Rust at 300 |
| --- | ---: | ---: | ---: | ---: |
| First 30 students | 94.4 ms | 180.1 ms | 12.0 ms | 26.0 ms |
| Search with one hit | 62.7 ms | 135.6 ms | 9.0 ms | 16.8 ms |

The first page got slower on both backends despite a fixed page size. Profile the directory query and response assembly before extrapolating to larger schools. The extra students have no enrollment or academic history. This exercise measures directory growth only.

## How comparable the runs were

- Two isolated local integration fixtures ran on the same 8-core Apple M1 Pro with 16 GiB of RAM. V1 used Bun and PGlite. Rust used a release WASM fixture, a local Node bridge, Miniflare and SQLite-backed Durable Objects. Both services were warm. The webapp build was identical apart from the API origin.
- Machine load was high. The order reversed between rounds. The interactive report shows the range of paired ratios and the raw evidence preserves slow samples. Treat absolute latency, tail percentiles and resource usage as local observations.
- Both independent seeders produced 30 students, 21 guardians, five teachers and five classes. V1 returned six staff and Rust five on the shell and dashboard checks. Removing the three affected operations still gives a median of 48.9 ms on V1 and 10.4 ms on Rust. Counts cannot establish that every record or calculation is identical.
- An exploratory teacher query for September 14–19 returned eight events on V1 and six on Rust. The timed teacher workflow used September 14–15, with two events on both. Both child timetables returned five events. Calendar, financial history, attachments and photos can still differ between fixtures. Check the timetable discrepancy before a rollout.
- The mobile tests include the apps’ API package, HTTP transport and JSON decoding. They exclude Flutter rendering, device startup and cellular latency. The browser tests exclude OTP entry and use full navigation instead of in-app link transitions.

## Deployment decision

Run the same authenticated reads on matched staging data before making a traffic decision. First reconcile the staff and timetable differences. Then compare the first dashboard, teacher directory, token issuance and guardian home from the same network using deployed infrastructure. Follow that with a longer authorized test across several schools and a physical mobile device run. Cold starts and hosted database behavior were outside the local measurement.
