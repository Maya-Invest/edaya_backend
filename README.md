# EDaya Rust backend

The Admin, Staff, Guardian and Teacher applications use the [EDaya API](contracts/openapi.json). Rust implements the API, persistence, authorization and identity. The Worker runs on Cloudflare with SQLite-backed Durable Objects and private R2 storage.

## Development

Use Rust 1.92 with Clippy and rustfmt. Native tests and contract checks run from this checkout alone.

```sh
cargo test --workspace --locked
cargo xtask verify
```

The [Rust CLI](tooling/xtask/src/main.rs), native tests and Worker share one [Cargo workspace](Cargo.toml) and lockfile. Install the Wasm target with `rustup target add wasm32-unknown-unknown` and run `cargo xtask check` for formatting, contract checks, native and Wasm Clippy and all test features. The [test guide](contracts/README.md) describes coverage and fixture maintenance.

To check the [90% line coverage gate](contracts/README.md#native-line-coverage), install `rustup component add llvm-tools-preview` once and run `cargo xtask coverage`. Open `.local/coverage/index.html` for individual lines and the separate contribution of shared scenarios.

For Worker builds, install Node 22 and Bun 1.4.4. Install the pinned tools once from the repository root.

```sh
rustup target add wasm32-unknown-unknown
cargo install --locked --version 0.9.0 worker-build
(cd tooling/cloudflare && bun install --frozen-lockfile --ignore-scripts)
cargo xtask build fixtures
```

Run `cargo xtask behavior` to build the fixture Worker and run the [shared behavioral suite](tooling/xtask/src/behavior.rs) on native SQLite and Miniflare. See [how the results are compared](contracts/README.md#shared-behavioral-tests).

[Cloudflare tooling](tooling/cloudflare) contains the Wrangler and Miniflare adapters. The [staging entrypoint](apps/cloudflare/staging/index.js) exposes only the additional private seed binding. `worker-build` generates the production WebAssembly loader. See [CI and releases](docs/ci.md) and [staging](docs/staging.md) for packaging, migrations and guarded deployment.

## Demo schools

Run `cargo xtask seed local` and leave it running. Choose localhost on port 9999 in the Staff webapp or mobile developer settings. Android emulators use `http://10.0.2.2:9999`. Each start creates disposable data for two schools. To reuse an up-to-date fixture build, run `cargo xtask serve --reuse-build --label local-demo --port 9999 --demo`.

| Client | Local sign-in email |
| --- | --- |
| Staff webapp (owner) | `a.kone@ecole-ci.edaya.dev` |
| Teacher | `a.toure@ecole-ci.edaya.dev` |
| Guardian | `m.kone@mail.ci` |

Request an email code in the app. The ready message gives the private `otp` mailbox path in an isolated directory under `.local/app-integration`. Delivery stays local. For persistent demo data, follow [staging demo schools](docs/staging.md#staging-demo-schools).

## Full client integration

After each client's normal dependency and generated API setup, run its repository command. Set `EDAYA_RUST_ROOT` to the absolute path of the tested Rust checkout. The client and Worker must agree on the schema fingerprint. Both runners build the fixture Worker by default. Set `EDAYA_RUST_REUSE_BUILD=1` after a matching fixture build to reuse it across client runs.

| Repository | All suites | One suite | Client benchmark |
| --- | --- | --- | --- |
| `edaya_frontend_legacy` | `bun run repo test rust` | `bun run repo test rust --suite availability` | `bun run repo test rust-benchmark` |
| `edaya_frontend` | `dart run edaya_repo:repo test rust` | `dart run edaya_repo:repo test rust api` | `dart run edaya_repo:repo test rust-benchmark` |

For custom clients, `cargo xtask serve --label client --port 14986` starts an empty loopback Worker. Add `--demo` for synthetic accounts and school history. Use `--reuse-build` only after building the same revision. The ready JSON contains `url`, `directory`, `schemaFingerprint`, `otp`, `clock` and `policy`. Stop the process to close the Worker. For local PDF rendering install Chromium via `tooling/cloudflare/node_modules/.bin/playwright install chromium`.

See [API benchmarks](testing/benchmarks/README.md) to measure the Rust API independently.

## Architecture

The default Cargo members run on the host. Build the Worker from `apps/cloudflare` or use the root `cargo xtask` commands. The Worker uses the Durable Object driver. Native tests use the same repository code with a bundled SQLite engine.

| Location | Responsibility |
| --- | --- |
| [School](crates/core/school/src) | Operations, membership and authorization within one school |
| [Platform](crates/core/platform/src) | Tenant policy, operators, school admission, support and cross-school projections |
| [Identity](crates/core/identity/src) | Accounts, sign-in, second factors, credentials and sessions |
| [Application](crates/application) | Coordinate work across cores, transactions, background jobs and external services |
| [Crypto adapter](crates/adapters/crypto) | Provide entropy, ES256 signing and the invitation vault |
| [Shared kernel](crates/kernel/src) | Identifiers, errors and contracts exchanged by School and Platform |
| [HTTP](crates/adapters/http) and [formats](crates/adapters/formats) | Parse requests, verify tokens, project responses, read and write CSV and XLSX, and render printable HTML |
| [SQLite](crates/adapters/sqlite) | Implement the storage ports, manage schemas and execute repository queries through the `Sql` trait |
| [Native driver](crates/adapters/sqlite-native) and [Durable Object driver](crates/adapters/sqlite-do) | Execute SQL through rusqlite and Cloudflare storage respectively |
| [Cloudflare app](apps/cloudflare) | Own the Worker configuration, [entrypoints](apps/cloudflare/src/runtime.rs), [routing](apps/cloudflare/src/runtime/routing.rs) and [private protocol](apps/cloudflare/src/runtime/partition.rs) for the ten Durable Object classes |
| [Contracts](contracts) and [catalogs](data/catalogs) | Publish the API schema and version shared dictionaries, permissions and templates |
| [Tooling](tooling) | Run [developer commands](tooling/xtask), local Workers and release checks through [Cloudflare tools](tooling/cloudflare) |
| [Backend tests](testing/backend) and [benchmarks](testing/benchmarks) | Keep synthetic fixtures, database integration tests and API workloads outside the deployable app |

Each [core crate](crates/core/README.md) has three modules. The domain defines rules and types. Ports describe storage and gateway operations. Services coordinate a use case with the ports supplied by the caller. School has [17 groups](crates/core/README.md#school-groups) and Platform has [eight](crates/core/README.md#platform-groups). The [application layer](crates/application/README.md) coordinates the three independent cores. The Worker supplies Cloudflare implementations of its ports. A [native test host](testing/application) drives shared workflows directly with SQLite.

The [adapter guide](crates/adapters/README.md) follows an enrollment from HTTP to SQLite and maps the same groups to their handlers and repositories. It also covers database ownership, file formats and print templates.

The [dependency policy](contracts/dependencies.json) checks Cargo dependencies. The [layer test](testing/backend/tests/core_layers.rs) checks imports inside all three core crates. Run `cargo test --locked -p edaya-school domain::` to exercise business rules without a Worker or database. Use `cargo test --locked -p edaya-tests --test sqlite billing::` for a focused [database suite](testing/backend/tests/sqlite).

### Storage and runtime

The [ten Durable Object classes](docs/durable-objects/implementation.md) use independent SQLite stores. `School` holds shared definitions, staff grants, the school calendar, capacity and enrollment. A promotion closes the previous enrollment and opens the next one in one transaction. `SchoolYear` serves academic activity for a single school and year. A local copy of the relevant rosters and grants supports warm requests.

`SchoolFinance` maintains one ledger across years. `SchoolNotifications` serves the inbox and dispatches school jobs. `Conversation` stores one thread per school and conversation ID. `SchoolAnalytics` serves derived views. School also holds relational copies used by cross-year reads, imports and dependency checks. The [implementation log](docs/durable-objects/implementation.md) describes the remaining scaling tradeoffs.

For timetable generation, SchoolYear uses the shared School calendar when a second year exists. This keeps bookings for the same teacher visible across overlapping years. The [generation workflow](crates/application/src/timetable.rs) runs the [solver](crates/core/school/src/domain/timetable/planning/solver.rs) outside storage. The [commit](apps/cloudflare/src/runtime/timetable.rs) rechecks policy, access and the snapshot revision before replacing lessons in one transaction. A concurrent edit returns HTTP 409 with `TIMETABLE_INPUT_CHANGED`.

Student directory pages and report rosters use French ordering. The database stores [ICU sort keys](https://docs.rs/icu_collator/2.4.1/icu_collator/struct.CollatorBorrowed.html#method.write_sort_key_to) for students and class labels. Recompute the keys for all existing rows in the same migration when changing collation data or options.

A separate `Platform` Durable Object owns the operator directory, organization and school projections and reporting facts. The tests initialize the platform and existing schools with isolated fixtures. Staff can also create an empty school or submit the full wizard with an accepted invitation. The [onboarding workflow](crates/application/src/onboarding.rs) resolves the primary contact through Account. The platform reserves the invitation and school ID, then the school commits its owner, calendar, curriculum, permission bindings, invitation queue and receipt together. School primes the required year objects and verifies their manifests. Then Platform publishes membership and consumes the invitation. An interrupted request can be retried with its original IDs and payload. An abandoned reservation after an ambiguous failure currently needs that retry.

The [published dataset and roles](data/catalogs/onboarding.json) are versioned in this repository. Review catalog changes and their checksums together. The current guard limits a single template submission to 100,000 generated class, offering and chapter progress rows. Large schools and custom datasets still require load and compatibility tests. The platform accepts versioned usage, delivery and failure updates from schools. Spark policy changes retain the pinned service restriction. Migrating existing tenants is outside V1.

The Worker authenticates the current account and session. Platform registers readers of school policy. School registers readers of roster and permission data. A watched change invalidates live copies before the transaction succeeds. Expired copies require a refresh. School suspension preserves the discovery and capability exceptions.

`Account` stores sessions, security state and preferences. `Identifier` handles keyed contact and credential lookups. The [identity adapter](apps/cloudflare/src/runtime/identity.rs) preserves public methods and checks access tokens against the current session. All issuers in one environment use the same private ES256 key.

School creation and ownership invitations use a dedicated `EDAYA_INVITATION_SECRET`. The [claim workflow](crates/application/src/identity.rs) coordinates identity checks, preparation and acceptance. The Worker supplies the private object calls. Scheduled recovery resumes ownership transfers even with mail disabled. When mail is enabled it also signals pending invitations. An uncertain send is retained for review.

During an ownership transfer the Platform object reserves the change. The School object records the new owner and membership changes with a receipt. The Platform object then updates the directory and revokes support grants. A retry or scheduled event finishes a reserved transfer after an interrupted response. This is a recoverable sequence across two objects. The school can reflect the change before its directory projection. Owner grants are derived on each request from the live school and pinned permission catalog.

For profile invitations the school stores the invitation and encrypted delivery token in the registration transaction. A versioned projection indexes keyed contact digests in Platform. A School alarm retries interrupted projection writes. The Rust delivery adapter sends email and enabled phone templates. The public Guardian inbox selects invitations by verified contact. The school checks that contact again before accepting the invitation.

The identity service stores teacher code digests. It activates a code only after delivery acceptance. Login checks teacher eligibility with Platform and the appropriate School object. Access tokens use a separate teacher audience and carry a school and teacher scope.

### Attachments and documents

Configure a private R2 bucket named `FILES`, a secret `EDAYA_FILE_SECRET` of at least 32 bytes and the public HTTPS API origin in `EDAYA_PUBLIC_ORIGIN`. Loopback HTTP is supported for local tests. The Worker issues encrypted links scoped to the method, actor, school, year and storage key. On each transfer the school checks current access. Upload completion verifies the content, writes a separate immutable copy and checks access again before committing the attachment. The Worker serves generated PDFs from private storage to authorized callers. A durable cleanup queue covers expired uploads, abandoned immutable copies and generated PDFs. Retired assets have a 30-day grace period and remain while a pending or failed renderer needs them.

The School object queues document work and allocates numbers inside its transaction. An alarm claims work under an expiring lease. The Rust [print adapter](crates/adapters/formats/src/print/mod.rs) escapes the selected fields, embeds approved images and requests a PDF through the Cloudflare Browser Run binding. Local rendering uses Chromium. Review layouts with staging examples before rollout.

A failed render stores `DOCUMENT_RENDER_UNAVAILABLE`. The [Worker renderer](apps/cloudflare/src/renderer.rs) logs `document.render_failed` with the template, failing step, HTTP status when available and up to five numeric service codes below 100,000. Browser errors can repeat document content and signed links. The renderer logs only known reasons and uses `unrecognized` for other messages or malformed JSON. For an unreadable error body, one exceeding 16 KiB or one still pending after a second, it keeps only the template, step and status.

Staging stores these lines in Workers Logs. Keep `invocation_logs` off there, because request URLs include signed file links. Run `cargo xtask build fixtures && node tooling/cloudflare/document-failure-test.mjs` to check this with a simulated browser binding.

The [template catalog](data/catalogs/document-templates.json) is pinned with the other baseline data. When rendering finishes the school checks both the claim and source version before attaching a PDF. Comment corrections keep the old publication visible until the revised document succeeds.

### Delivery and synchronization

Invitation links open the environment's Staff website. Email profile links use
`/invite/{role}/{token}` and WhatsApp buttons append `{role}/{token}` to the approved
`/account_linking/` base. School creation and ownership links use
`/invite/{school-creation|school-ownership}/link#token=…`. The fragment keeps
the credential out of the web request. The client environment selects the API.
See [provisioning and recovery](docs/cutover.md) for the canonical hosts.

School producers persist delivery requests with domain writes. SchoolNotifications claims school jobs. Platform tracks creation, ownership and profile invitations. After commit, the owning Durable Object publishes due jobs to Cloudflare Queues. Each message contains an opaque ticket and, for school deliveries, a school ID. Contact details, message text and invitation tokens stay out of the queue. Alarms publish future work, recover lost tickets and continue large batches. [Account alarms](docs/durable-objects/implementation.md#identity-projection-recovery) retry pending language and revocation updates independently of cron.

The [queue consumer](apps/cloudflare/src/runtime/dispatch.rs) runs in the same Rust Worker. It asks the owner to claim the current job before sending. SchoolNotifications checks access, policy and current contact or device. DeliveryLimiter reserves a slot for each attempt at the provider quota shared by senders. The [delivery adapter](apps/cloudflare/src/runtime/providers.rs) calls Cloudflare Email, WhatsApp and FCM outside the object. A confirmed throttle allows a retry. An inconclusive send stops for inspection. Delivery receipts leave the issuer's invitation edit revision intact. Sign-in codes keep their synchronous path.

Before the first deployment, provision the two queues named in the target Wrangler configuration. Staging uses `edaya-staging-rs-notifications` and `edaya-staging-rs-notifications-dlq`. The consumer takes up to four messages per batch with zero configured batching delay and up to four concurrent batches. A failed queue operation gets four retries at five-second intervals. Check `dispatch.completed` for queue wait, processing time and outcome. Inspect `dispatch.publish_failed`, `dispatch.retry` and `dispatch.dead_letter` for failures. After fixing a processing failure, replay the original dead-letter message to the same environment's main queue. Stale tickets cannot claim a new attempt. Review uncertain provider outcomes before any manual resend.

Run `cargo xtask build fixtures && node tooling/cloudflare/dispatch-test.mjs` to exercise invitations, school notifications and throttling without cron or external providers. Live provider status and delivery callbacks are outside the standalone smoke test.

Account projects language changes and revocation events to Platform with a retry queue. Platform keeps the account revision and queues each school copy, including memberships added after the language choice. A school uses its default if the account has no override. Platform activity and delivery details can lag their source school. Acknowledgements only retire the change that was actually delivered.

[The Rust import adapter](crates/adapters/formats/src/tabular/mod.rs) reads and writes CSV and spreadsheets. The school owns validation, revisions, resolutions and the durable import job. Spreadsheet parsing and document rendering run outside its transaction.

See the [school import guide](docs/imports.md) for a sample file, the correction workflow and local performance checks.

### Worker settings

[The example configuration](apps/cloudflare/wrangler.example.jsonc) has placeholder origins and a private bucket. The [staging configuration](apps/cloudflare/wrangler.staging.jsonc) is standalone. Supply credentials separately.

| Setting | Purpose |
| --- | --- |
| `EDAYA_ORIGINS` | List each trusted browser origin, including the port for local development. WebAdmin and WebApp must use distinct origins. Each gets its own HttpOnly session cookie on the API host. |
| `EDAYA_PLATFORM_BOOTSTRAP` | Optional private JSON secret with `subjectId` and `email` of a preverified operator from the issuer. Only used when the operator table is empty. Remove after setup. It cannot restore a disabled operator or overwrite existing settings. |
| `EDAYA_SIGNING_KEY` | Private P-256 PKCS#8 key in unpadded base64url. Keep the key stable across restarts and releases within an environment. |
| `EDAYA_INVITATION_SECRET`, `EDAYA_FILE_SECRET` | Separate private keys shared only by the relevant services. Keep them out of source control. |
| `REQUIRE_PRIVILEGED_TOTP` | Set to `true` to require an authenticator for privileged accounts. |
| `EDAYA_PHONE_METHODS` | A JSON string listing `business` and `invitation` arrays of enabled `whatsapp` methods. SMS is unavailable. Lists default to empty. Configure only routes supported by the private providers and issuer. |
| `EDAYA_DELIVERY_DETAIL_DAYS` | Optional positive number of days to retain detailed delivery trails. School alarms prune eligible detail while keeping summaries. |
| `EDAYA_EMAIL_PER_SECOND`, `EDAYA_WHATSAPP_PER_SECOND`, `EDAYA_PUSH_PER_SECOND` | Queued sends per second across schools. Initial settings are 10, 10 and 50 respectively. Tune them to the provider quotas. |

Browser requests use credentialed fetch. The API appends the unpadded base64url encoding of the trusted browser origin to the session cookie name. Each app requires a fresh sign-in after moving from the shared cookie. Ordinary sign-out ends only that session. Sign-out-all revokes every session for the account, including other apps and devices. Native bearer credentials and API-origin provisioning are unchanged.

The Worker expects all ten SQLite-backed namespaces listed in the [Wrangler configuration](apps/cloudflare/wrangler.example.jsonc). Use fresh namespaces for this cutover. From `apps/cloudflare` the normal build command is `worker-build --release --no-opt . --locked`. The local test feature enables synthetic data and local delivery capture for isolated client tests. Never deploy a fixture build.

See [Guardian social authentication](docs/social-auth.md) for the optional provider configuration and additive API.
