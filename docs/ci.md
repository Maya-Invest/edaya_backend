# Rust Worker CI and releases

Review the [API dependency inventory](api-inventory.md) before preparing a release.

Each run checks out one immutable commit of this repository. No sibling checkout,
PostgreSQL server, local credentials or live provider is needed for validation.

| GitHub event | Work performed |
| --- | --- |
| Push to `dev` or another non-release branch | Run workspace Clippy, WebAssembly Clippy and unit tests in parallel. |
| PR into `staging` or `main` | Run quality, units, the target build, three integration groups and full validation. |
| Manual `pr_validation` | Select staging or production and optionally a source revision. Stops after full validation. |
| Push to `staging` | Qualify the commit, check migrations and release `edaya-staging-rs`. |
| Push to `main` | Qualify the commit, check migrations and release `edaya-production-rs-v2`. |
| Manual `deploy` | Run from the destination branch. An optional `source_ref` can select a previous revision of that branch that supports the current Cargo workflow. |
| Manual `staging maintenance` | Preview or perform a guarded reset or recovery of the two Rust demo schools. |

Use `qualification / Full validation` as the required check on release PRs.
Newer development pushes and PR runs cancel superseded checks. Deployments are
serialized per environment. Staging maintenance uses the same lock as staging releases.

## Parallel checks and compiled caches

After preparation, three GitHub-hosted runners check the same commit. The
`quality-native` job checks contracts, release configurations, formatting,
workflows and workspace Clippy. The `quality-wasm` job runs Clippy with all
features for the Worker and Durable Object adapter. The `unit` job tests
libraries, documentation and binaries. Qualification requires a successful
receipt from each job.

The [compiled cache action](../.github/actions/cache-rust-check/action.yml)
keeps separate Cargo debug outputs for each job, OS and architecture. Changes
to Cargo manifests, the lockfile, Cargo configuration, pinned toolchain setup
or cache action invalidate the key. Cargo checks source freshness on every
run. These checks disable incremental compilation and debug symbols to keep
archives small. Release builds and deployment evidence stay outside the cache.

In each job log, look for `Cache restored from key: rust-check-` to confirm
a compiled cache hit. The `deps-native` cache holds downloaded dependencies.
When a manual run selects a different commit, CI uses that revision's combined
`quality` command and skips the compiled cache for compatibility.

## Run locally

Use Node 22, Bun 1.4.4, and Rust 1.92.0 with Clippy and rustfmt.
Run these from the repository root with a clean checkout.

```sh
rustup target add wasm32-unknown-unknown
rustup component add llvm-tools-preview
cargo install --locked --version 0.9.0 worker-build
(cd tooling/cloudflare && bun install --frozen-lockfile --ignore-scripts)
export CI_TARGET=staging
cargo xtask ci qualify
cargo xtask ci migration
```

Use `CI_TARGET=production` to test the production package. Both commands run
locally and perform dry runs only. GitHub also runs checksum-pinned actionlint.
`cargo xtask ci quality` runs both quality stages locally. The individual
commands are `quality-native`, `quality-wasm`, `unit`, `build`, `integration-services`,
`integration-adapters-http`, `integration-seed-native` and `finalize`. The
integration commands require a build for the same commit and environment.

The unit stage runs the [native line coverage gate](../contracts/README.md#native-line-coverage)
before recording success. Each of the five business crates must reach 90%.
The unit workflow uploads the HTML and JSON reports from `.local/coverage/`
even when coverage falls short. Run `cargo xtask coverage` to repeat this step locally.

During the [ten-object cutover](../contracts/cutover/README.md), quality
checks the frozen API and inventory. Before packaging the target, the build runs
the [shared behavioral suite](../contracts/README.md#shared-behavioral-tests)
on native SQLite and Miniflare, then checks 71 HTTP cases against the fixture Worker.
Use `cargo xtask cutover --http-only` to reproduce both checks or
`cargo xtask behavior` for the shared suite alone. Run
`cargo xtask cutover` for native tests and the full benchmark comparison.
Local latency flags are for review and do not block CI.

* Services exercises the Rust integration tests, SQL stores and query-cost limits.
* Adapters and HTTP runs the actual JS and Wasm upload in Miniflare with synthetic
  credentials. Staging includes the private seed lifecycle and authentication journeys.
  Production checks the release without fixture or demo handlers. A comparison
  of operation paths against the base revision is saved when available.
* Seed and native checks synthetic account encryption, scoped demo reset and
  fixture-enabled identity tests. No fixture build enters the release artifact.

The optional [full client suites](../README.md#full-client-integration) run independently.

## Configure GitHub

Create the two environments under **Settings → Environments**. Restrict each
to the corresponding release branch and set any required reviewers. Verify
the selected Cloudflare account, custom domain, bucket and provider settings
before the first push to a release branch.

| Environment | Branch | Rust hostname | Existing R2 bucket |
| --- | --- | --- | --- |
| `staging` | `staging` | `staging.api-rs.edayaplus.com` | `edaya-staging` |
| `production` | `main` | `api-rs.edayaplus.com` | `edaya-production-rs-v2` |

Both configurations keep the Rust Worker on a separate domain and use
the Rust object-key prefixes. Review the [production configuration](../apps/cloudflare/wrangler.production.jsonc)
before enabling production. This workflow never imports accounts or changes client defaults.

| Environment setting | Purpose |
| --- | --- |
| Variable `CLOUDFLARE_ACCOUNT_ID` | Cloudflare account for that target. |
| Secret `CLOUDFLARE_API_TOKEN` | Token scoped for the target Worker, custom domain and configured bindings. Staging maintenance also uses remote service bindings. |
| Secret `EDAYA_WORKER_SECRETS` | Optional private JSON for initial provisioning or rotation. Use target-specific values with the exact keys validated by [the Rust CLI](../tooling/xtask/src/seed.rs). |
| Secret `EDAYA_STAGING_DEMO` | Staging only. The [demo account mapping](staging.md#staging-demo-schools) for maintenance. |

For an existing Worker, leave `EDAYA_WORKER_SECRETS` unset to retain its
Cloudflare secrets. The release checks required names before upload. On
`edaya-staging-rs` only, if the sole missing key is `EDAYA_SIGNING_KEY`, CI
generates a new private key on the runner and supplies just that key to
Wrangler with the release. Subsequent deployments reuse the key in Cloudflare.
Do not upload a legacy provisioning file over this configuration. For a new
Worker, supply the private JSON in that environment. Wrangler provisions the
secrets with the code. Remove the provisioning input after the first successful
release unless it is deliberately managed in GitHub. Preserve signing and
encryption keys across releases. The new `EDAYA_SIGNING_KEY` must decode to a
P-256 PKCS#8 private key. Never reuse the staging file in production.

## Qualification and recovery

Each stage records its commit, target, run ID, attempt, duration and outcome.
The release manifest hashes the OpenAPI contract, upload configuration, JS and
Wasm. Finalization requires a successful receipt from every stage. The migration
job restores that artifact, reopens populated SQLite schemas, verifies Wrangler
can upload identical bytes, and records the Durable Object class migrations.
Wrangler applies class migrations during deployment. SQLite schema changes
apply on object initialization. The deployment job verifies the migration
receipt and uploads the qualified modules without recompiling. It then checks
the live API reference, authentication methods, public keys and browser origin.
It also checks that an unauthenticated request to `/core/authorization/profiles`
returns 503 during the API pause and 401 after reopening.

The first production package has `PAUSE_API`, `PAUSE_SCHEDULER` and
`PAUSE_JOBS` set to `true`. Only CORS preflight and the three public discovery
GETs (`/reference`, `/auth/edaya/methods`, `/.well-known/jwks.json`) remain
available. Production smoke tests exercise the packaged state and then open
the same modules locally. After the [cutover checks](durable-objects/README.md#7-clean-cutover-runbook),
qualify and release a configuration with `PAUSE_API=false` first. Verify access
before releasing the configuration with the scheduler and jobs resumed.
Staging starts open for the rehearsal.

For an incomplete attempt, rerun **all jobs** so all evidence belongs to the
same attempt. A failed live check can follow a successful upload. Inspect the
active version before retrying. A code rollback does not roll back stored data.

Maintenance defaults to a dry run without credentials. For a live operation,
select `staging`, disable the dry run and enter `STAGING MAINTENANCE`.
`recover` resumes idempotent seeding and preserves edits. `reset-reseed`
replaces edits in the two marked demo schools. Both finish with verification.
