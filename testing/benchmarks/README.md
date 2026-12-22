# Rust API benchmarks

For local receiver counts, SQLite rows and projected monthly charges, see the [Durable Object simulator](../../docs/durable-objects/cost.md). Its instrumented run is separate from latency benchmarking.

Run `cargo xtask benchmark` after [installing the Worker tools](../../README.md#development). It starts a fresh loopback Worker on port 14982, signs in as the demo staff owner, teacher and guardian, and validates each response. Use `--reuse-build` after `cargo xtask build fixtures` to skip recompilation.

The [workloads](workloads.json) cover session restoration, tokens, access, dashboards, directories, teaching and family views, and a teacher edit. The runner warms each operation and measures 100 samples by default. It tests mixed reads at 1, 10, 50 and 100 concurrent requests, then populates a larger student directory and measures list and search operations. Failures count against throughput and fail the command. Only successful requests contribute to latency percentiles.

```sh
API_SAMPLES=4 SCHOOL_SIZES=30,31 cargo xtask benchmark --reuse-build
```

`API_SAMPLES` accepts 4 through 1000. `SCHOOL_SIZES` is a nondecreasing comma-separated list from 30 to 10000 and defaults to `30,300`. The ignored file `.local/bench/api.json` records request and error counts, bytes, successful requests per second, and p50, p95 and p99 latency in milliseconds. Keep the machine and workload constant when comparing runs.

## Optional staging measurements

Only use `cargo xtask benchmark --staging` with authorization to measure the Rust staging API. Set `EDAYA_BENCH_STAGING_FILE` to a private JSON file with a `rust` object containing `staff`, `teacher` and `guardian` entries. Each needs `base`, `accessToken`, `kind`, `actorId`, `schoolId` and `year` for the matching demo identity. The CLI checks the staging origin, school, actor and academic year before sending any requests. It performs one preflight and ten sequential samples of each allowed read and writes `.local/bench/staging.json`. It skips login, mutation, load and population phases.

The [client repositories](../../README.md#full-client-integration) own the browser and Dart measurements.
