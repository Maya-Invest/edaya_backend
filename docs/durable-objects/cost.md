# EDaya Durable Object cost simulator

See the [cost-control proposal](cost-controls.md) for proposed release checks, large-inbox tests and a response plan for unexpected write volume.

Open [dashboard.html](../../tooling/cloudflare/do-cost/dashboard.html) directly in a browser. It runs offline with a [local fixture profile](../../tooling/cloudflare/do-cost/fixture.json) for the [ten-class Worker](implementation.md). It reads no Cloudflare account, staging data or credentials.

Drag a horizontal slider, use the arrow keys for small adjustments or enter an exact value above the track. Expand **More settings & API request mix** to change routing, storage, background work or the relative frequency of each operation.

Expand any object class to see its storage and request limits, effective active time and operations by request count. The three class multipliers apply independently. **Requests ×** scales calls and their associated SQL work, **Storage ×** scales database size and **Active time ×** scales milliseconds per call. For example, `{"classes":{"SchoolYear":{"traffic":2,"size":1.5,"time":0.8}}}` models twice the calls, 50% larger databases and 20% shorter calls. Instance counts and public API traffic stay fixed. **Reset class** restores just that row. The monthly summary below the ten classes combines all changes.

For the CLI, use Node 22+ from the backend root.

```sh
node tooling/cloudflare/do-cost/run.mjs
node tooling/cloudflare/do-cost/run.mjs --html do-cost.html
node tooling/cloudflare/do-cost/run.mjs --scenario '1,000 schools' --json
node tooling/cloudflare/do-cost/run.mjs --config edaya-do-estimate.json
node --test tooling/cloudflare/do-cost/model.test.mjs
```

**Export JSON** saves the full estimate, including reusable inputs. The CLI also accepts partial overrides such as `{"schools":250,"share":2,"mix":{"Open thread":0.01}}`. Use `--help` for all eight presets.

After editing the model, fixture, `dashboard.html.in` or `dashboard.mjs`, regenerate the standalone dashboard with `node tooling/cloudflare/do-cost/run.mjs --html tooling/cloudflare/do-cost/dashboard.html`.

## Reading the estimate

The [cutover scenario](README.md#load-and-cost-validation) assumes 100 schools with 1,500 students each, 1.2 accounts per student, 25% daily activity, 61 API calls per active account and 22 active days. That gives 45,000 daily active accounts and 60.39 million public calls per month. The example mix directs 63% of public calls to SchoolYear. Eight active hours and a 26× peak give about 2,478 public requests per second.

A 10% traffic share for the busiest school and 95% for its current year put about 148 requests/s on one SchoolYear. With 1,000 schools at the same concentration the estimate exceeds 1,480 requests/s. Reduce the share to simulate a more even distribution. The [1,000 requests/s soft limit and 10 GB SQLite limit](https://developers.cloudflare.com/durable-objects/platform/limits/) apply to an individual object. Actual capacity depends on the work each request performs.

The 100-school scenario estimates **$72.65 per month for Durable Objects**, down from **$5,909.95** with school-wide replication. That saves **$5,837.30 per month (98.8%)** at 19,800 openings, 990,000 existing-thread reads and five retained years. Both estimates use the same workload, prices, rounding and account allowances. The shared Workers subscription adds $5 to either total.

| Monthly meter | With replication | Thread only | Previous cost | New cost |
|---|---:|---:|---:|---:|
| DO requests | 125,562,320 | 127,542,320 | $18.75 | $19.05 |
| Duration in GB-s | 160,720 | 163,254 | $0 | $0 |
| Rows read | 17,202,225,500 | 10,399,608,800 | $0 | $0 |
| Rows written | 5,686,323,500 | 50,768,300 | $5,637 | $1 |
| Storage in GB-month | 1,275.72 | 267.04 | $254.20 | $52.60 |

The dashboard and CLI compare the [archived measurements](../../tooling/cloudflare/do-cost/replicated.json) with the [new profile](../../tooling/cloudflare/do-cost/fixture.json) on every change. The old calibration scales the same three opening counters as the original simulation. The current calibration includes all measured receivers on opening and reading a thread. The JSON export includes both usage totals and the estimated difference.

### SQLite cross-check

[Conversation](implementation.md#w8--conversations) uses one thread database. SchoolNotifications checks access against its shared school data. For 1,500 students and five years, a complete opening fell from 285,184 writes to **310** across all objects. Conversation writes 33 rows, School writes 85 and SchoolNotifications writes 192. A warm read now makes four DO calls instead of two, including authorization and release. The two SchoolNotifications calls write five rows in total. The local thread read writes zero.

The [scaled demo](../../tooling/cloudflare/do-cost/roster.mjs) adds one linked guardian per additional student, classes of up to 30 and seven subjects per class. It keeps the same students each year, with closed placements in earlier years. It holds grades, payments, messages and other business history fixed. The samples measure roster growth. A longer thread or a school with extensive inbox history can increase storage and projection work.

| Students | Years | Previous MB per thread | New MB per thread | Previous thread writes | New thread writes |
|---:|---:|---:|---:|---:|---:|
| 30 | 1 | 1.39 | 0.25 | 2,780 | 33 |
| 30 | 5 | 2.08 | 0.25 | 8,060 | 33 |
| 300 | 1 | 3.04 | 0.25 | 16,838 | 33 |
| 300 | 5 | 9.15 | 0.25 | 58,910 | 33 |
| 1,500 | 1 | 10.36 | 0.25 | 79,318 | 33 |
| 1,500 | 5 | 40.76 | 0.25 | 284,910 | 33 |

For each cohort, the profiler records the largest observed [SQLite database size](https://developers.cloudflare.com/durable-objects/api/sqlite-storage-api/#databasesize) per class in bytes, including indexes. It creates two distinct threads and reads the first twice. The second opening and second read supply the counters after warming shared databases. Both new threads measured 249,856 bytes in every cohort. The simulator uses decimal MB and GB and assumes these local counters represent hosted usage. The paid per-object limit applies to one database.

The model uses the measured sizes for School, SchoolYear, SchoolFinance, SchoolNotifications, SchoolAnalytics and Conversation. Between samples it interpolates linearly along each axis. Below 30 students it holds the 30-student size. Above 1,500 students or five years it extends the last measured slope. Treat those extrapolations as stress tests. The dashboard labels the range and exposes the samples under **SQLite measurements**. Use per-class storage multipliers for additional retained data.

The local email registration run created 31 Account objects and 156 Identifier objects. There were 31 each for contact, destination, session handle and OTP, plus 32 rate buckets including the shared IP. The default uses five Identifier databases per account. An [expired row cleanup](../../crates/adapters/sqlite/src/identity/store.rs) leaves the schema and [object owner](../../crates/adapters/sqlite/src/partition/mod.rs) in place. Additional logins, contacts, IPs and session rotation may increase the retained count. Each additional Identifier per account adds about 37.6 GB at 180,000 accounts. Previously exported inputs retain their original identifier setting.

### What was measured

The [local profiler](../../tooling/cloudflare/do-cost/profile.mjs) wraps each receiver in Miniflare. It captures nested calls, SQLite cursor rows after consumption, alarm scheduling writes and database bytes. The 30-student demo runs the 18 [benchmark operations](../../testing/benchmarks/workloads.json) plus balance, inbox, attendance draft, opening a thread and reading a thread. Each operation runs once for setup and five more times with validated responses. Mutations use fresh IDs where applicable. The simulator takes one repeat sample with the median call count. A new conversation still creates its own database on each opening.

The profile stores each receiver as `[calls, rows read, rows written]` and the largest observed database size per class among selected samples. The Platform size comes from initial visits because the policy is cached on warm requests. The aggregate counters contain no request bodies, SQL, tokens or object IDs. During profiling the harness runs queue producers and counts alarm scheduling but skips queue consumers and alarm handlers. Never use these instrumented runs for timing.

### What was assumed

- The [model](../../tooling/cloudflare/do-cost/model.mjs) normalizes operation weights to total public traffic. It scales all receiver counters for a new thread and a warm detail read. Other per-operation counters still use the 30-student sample. Use read and write multipliers to stress larger queries, projections or data sets. Onboarding, imports and initial seeding are outside the default workload.
- Time averages 10 effective active milliseconds per DO call, excluding overlap on the same object. Each second consumes 0.128 GB-s. Use observed billed duration divided by requests and 0.128 to calibrate seconds per call. Retries scale calls, rows and duration together.
- The model adds 0.2 provider deliveries per active account-day, 12 reference refreshes and two alarm invocations per school day. A dispatch includes two notification calls and one provider reservation. One refresh touches School, Platform and SchoolYear. Alarm work includes one rearm. Maintenance budgets two Platform calls and one Account call per five-minute interval over 30 days. The Account allowance estimates independent [owner alarm work](implementation.md#identity-projection-recovery). Cron contacts only Platform. DeliveryLimiter uses estimated counters and a 1 MB store.
- Storage assumes 0.1 existing conversations per student and five retained years. At baseline, 15,000 existing threads plus half of 19,800 uniformly distributed openings give 24,900 average databases, or 6.22 GB-month for Conversation, down from 1,014.91. The estimate assumes fresh thread-only databases. Increase the Conversation storage multiplier to allow for additional messages. All schools have equal size. Platform adds an assumed 200 bytes per additional student. The limiter's 1 MB budget exceeds its measured startup size of 204,800 bytes. Reservation history depends on traffic.
- Peak estimates assume synchronized active traffic, one provider scope and even distribution across active accounts and threads within each school. A single retained year takes all year traffic. Older traffic is split equally across prior years. The model estimates demand without simulating queue delays, contention or dropped requests.

### Billing scope

The [Workers Paid rate card](https://developers.cloudflare.com/durable-objects/platform/pricing/) is encoded in `prices`. Apply allowances once to the combined usage, then round positive excess up to whole billing units. These are millions for requests, GB-s and rows, and GB-month for storage. The class breakdown prorates each resulting charge by usage. Each scenario assumes the full account allowances are available. The shared $5 subscription appears separately. Worker execution, Queues, R2, provider fees and taxes are excluded.

### Refresh the local snapshot

After [installing the Worker tools](../../README.md#development), use the loopback fixture on port 14982. Review the snapshot before replacing the checked-in inputs. Rebuild the HTML after changing them.

```sh
cargo xtask build fixtures
cargo xtask benchmark --do-profile
node tooling/cloudflare/do-cost/snapshot.mjs > .local/bench/snapshot.json
diff -u tooling/cloudflare/do-cost/fixture.json .local/bench/snapshot.json
```

The raw per-operation counters are in `.local/bench/do-profile.json`. Inspect the first visits separately when estimating the cost of initializing new schools. The command above retains the checked-in storage calibration. To also refresh the six roster samples use the following commands after the profile run.

```sh
for students in 30 300 1500; do
  for years in 1 5; do
    cargo xtask benchmark --do-storage "$students" "$years" || break 2
  done
done
node tooling/cloudflare/do-cost/snapshot.mjs --storage > .local/bench/snapshot.json
diff -u tooling/cloudflare/do-cost/fixture.json .local/bench/snapshot.json
```

Random IDs and SQLite page splits can move the measured byte counts slightly. The snapshot builder checks both fresh database sizes and the presence of the authorization calls. Keep replicated.json unchanged as the historical comparison. Review the generated data before replacing `fixture.json`.
