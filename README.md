# EDaya Rust backend

The Admin, Staff, Guardian and Teacher applications use the [EDaya API](contracts/openapi.json). Rust implements the API, persistence, authorization and identity. The Worker runs on Cloudflare with SQLite-backed Durable Objects and private R2 storage.

## Development

Use Rust 1.92 with Clippy and rustfmt. Native tests and contract checks run from this checkout alone.

```sh
cargo test --workspace --locked
cargo xtask verify
```

The [Rust CLI](tooling/xtask/src/main.rs), native tests and Worker share one [Cargo workspace](Cargo.toml) and lockfile. Install the Wasm target with `rustup target add wasm32-unknown-unknown` and run `cargo xtask check` for formatting, contract checks, native and Wasm Clippy, all test features and the synthetic account export check. The [test guide](contracts/README.md) describes coverage and fixture maintenance.

For Worker builds, install Node 22 and Bun 1.4.4. Install the pinned tools once from the repository root.

```sh
rustup target add wasm32-unknown-unknown
cargo install --locked --version 0.9.0 worker-build
(cd tooling/cloudflare && bun install --frozen-lockfile --ignore-scripts)
cargo xtask build fixtures
```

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

After each client's normal dependency and generated API setup, run its repository command. The runners default to a sibling `edaya_backend_rust`. Set `EDAYA_RUST_ROOT` to its absolute path to use another checkout. The client and Worker must agree on the schema fingerprint. Both runners build the fixture Worker by default. Set `EDAYA_RUST_REUSE_BUILD=1` after a matching fixture build to reuse it across client runs.

| Repository | All suites | One suite | Client benchmark |
| --- | --- | --- | --- |
| `edaya_frontend` | `bun run repo test rust` | `bun run repo test rust --suite availability` | `bun run repo test rust-benchmark` |
| `edaya_mobile` | `dart run edaya_repo:repo test rust` | `dart run edaya_repo:repo test rust api` | `dart run edaya_repo:repo test rust-benchmark` |

For custom clients, `cargo xtask serve --label client --port 14986` starts an empty loopback Worker. Add `--demo` for synthetic accounts and school history. Use `--reuse-build` only after building the same revision. The ready JSON contains `url`, `directory`, `schemaFingerprint`, `otp`, `clock` and `policy`. Stop the process to close the Worker. For local PDF rendering install Chromium via `tooling/cloudflare/node_modules/.bin/playwright install chromium`.

See [API benchmarks](testing/benchmarks/README.md) to measure the Rust API independently.

## Architecture

The default Cargo members run on the host. Build the Worker from `apps/cloudflare` or use the root `cargo xtask` commands. The Worker uses the Durable Object driver. Native tests use the same repository code with a bundled SQLite engine.

| Location | Responsibility |
| --- | --- |
| [School](crates/core/school/src) | Operations, membership and authorization within one school |
| [Platform](crates/core/platform/src) | Tenant policy, operators, school admission, support and cross-school projections |
| [Identity](crates/core/identity/src) | Accounts, sign-in, second factors, credentials and sessions |
| [Shared kernel](crates/kernel/src) | Identifiers, errors and contracts exchanged by School and Platform |
| [HTTP](crates/adapters/http) and [formats](crates/adapters/formats) | Parse requests, verify tokens, project responses, read and write CSV and XLSX, and render printable HTML |
| [SQLite](crates/adapters/sqlite) | Implement the storage ports, manage schemas and execute repository queries through the `Sql` trait |
| [Native driver](crates/adapters/sqlite-native) and [Durable Object driver](crates/adapters/sqlite-do) | Execute SQL through rusqlite and Cloudflare storage respectively |
| [Cloudflare app](apps/cloudflare) | Own the Worker configuration, [entrypoints](apps/cloudflare/src/runtime.rs), [routing](apps/cloudflare/src/runtime/routing.rs) and [School](apps/cloudflare/src/runtime/school.rs), [Platform](apps/cloudflare/src/runtime/platform.rs) and [Identity](apps/cloudflare/src/runtime/identity.rs) objects |
| [Contracts](contracts) and [catalogs](data/catalogs) | Publish the API schema and version shared dictionaries, permissions and templates |
| [Tooling](tooling) | Run [developer commands](tooling/xtask), [account export validation](tooling/staging-accounts), local Workers and release checks through [Cloudflare tools](tooling/cloudflare) |
| [Backend tests](testing/backend) and [benchmarks](testing/benchmarks) | Keep synthetic fixtures, database integration tests and API workloads outside the deployable app |

Each [core crate](crates/core/README.md) has three modules. The domain defines rules and types. Ports describe storage and gateway operations. Services coordinate a use case with the ports supplied by the caller. School has [17 groups](crates/core/README.md#school-groups) and Platform has [eight](crates/core/README.md#platform-groups). The Worker coordinates workflows across the three independent cores.

The [adapter guide](crates/adapters/README.md) follows an enrollment from HTTP to SQLite and maps the same groups to their handlers and repositories. It also covers database ownership, file formats and print templates.

The [dependency policy](contracts/dependencies.json) checks Cargo dependencies. The [layer test](testing/backend/tests/core_layers.rs) checks imports inside all three core crates. Run `cargo test --locked -p edaya-school domain::` to exercise business rules without a Worker or database. Use `cargo test --locked -p edaya-tests --test sqlite billing::` for a focused [database suite](testing/backend/tests/sqlite).

### Storage and runtime

A `School` Durable Object owns all years of one school. Year identifiers scope classes, enrollments and reads. A promotion closes the previous enrollment and opens the next one in a single transaction. The unique active-enrollment index and the capacity check also share this boundary. The tests inject a failure between the two writes and race two requests for a single seat. Splitting years across objects would require coordinating these commits.

For class and school timetable generation, the Worker gets an authorized snapshot from School and runs the [solver](crates/core/school/src/domain/timetable/planning/solver.rs) outside the storage transaction. Before replacing lessons, the Worker refreshes the platform policy and School rechecks access and the snapshot revision. A concurrent edit returns HTTP 409 with `TIMETABLE_INPUT_CHANGED`. The caller can generate again using current data. School writes the replacement in batches within one transaction. The [Worker](apps/cloudflare/src/runtime/timetable.rs) returns the completed timetable only after commit.

Student directory pages and report rosters use French ordering. The database stores [ICU sort keys](https://docs.rs/icu_collator/2.4.1/icu_collator/struct.CollatorBorrowed.html#method.write_sort_key_to) for students and class labels. Recompute the keys for all existing rows in the same migration when changing collation data or options.

A separate `Platform` Durable Object owns the operator directory, organization and school projections and reporting facts. The tests initialize the platform and existing schools with isolated fixtures. Staff can also create an empty school or submit the full wizard with an accepted invitation. The Worker resolves the primary contact through the Identity object. The platform reserves the invitation and school ID, then the school commits its owner, calendar, curriculum, permission bindings, invitation queue and receipt together. Only then does the platform publish membership and consume the invitation. An interrupted request can be retried with its original IDs and payload. An abandoned reservation after an ambiguous failure currently needs that retry.

The [published dataset and roles](data/catalogs/onboarding.json) are versioned in this repository. Review catalog changes and their checksums together. The current guard limits a single template submission to 100,000 generated class, offering and chapter progress rows. Large schools and custom datasets still require load and compatibility tests. The platform accepts versioned usage, delivery and failure updates from schools. Spark policy changes retain the pinned service restriction. Migrating existing tenants is outside V1.

School requests read a policy snapshot from the Platform object. Each School object verifies the user and the school on that snapshot before applying it. A sequential request after suspension is denied, with exceptions for discovery and capabilities. The extra lookup through one central object needs load testing. A suspension that races an in-flight school transaction can take effect after that transaction has already started.

The `Identity` Durable Object stores the account directory, verified identifiers, MFA, OTP challenges, revocation state and a separate encrypted ES256 signing key. It issues opaque browser and native credentials. The school API verifies signed access tokens and their session status through the object. The [HTTP adapter](apps/cloudflare/src/runtime/identity.rs) restricts public methods explicitly. The SQL transaction completes before outbound deliveries.

School creation and ownership invitations use a dedicated `EDAYA_INVITATION_SECRET`. The Worker coordinates identity checks, preparation and acceptance over private object calls. Scheduled maintenance resumes unfinished work and delivers pending messages. An uncertain send is retained for review.

During an ownership transfer the Platform object reserves the change. The School object records the new owner and membership changes with a receipt. The Platform object then updates the directory and revokes support grants. A retry or scheduled event finishes a reserved transfer after an interrupted response. This is a recoverable sequence across two objects. The school can reflect the change before its directory projection. Owner grants are derived on each request from the live school and pinned permission catalog.

For profile invitations the school stores the invitation and encrypted delivery token in the registration transaction. A versioned projection indexes keyed contact digests in Platform. A School alarm retries interrupted projection writes. The Rust delivery adapter sends email and enabled phone templates. The public Guardian inbox selects invitations by verified contact. The school checks that contact again before accepting the invitation.

The Identity object stores teacher code digests. It activates a code only after delivery acceptance. Login checks teacher eligibility with Platform and the appropriate School object. Access tokens use a separate teacher audience and carry a school and teacher scope.

### Attachments and documents

Configure a private R2 bucket named `FILES`, a secret `EDAYA_FILE_SECRET` of at least 32 bytes and the public HTTPS API origin in `EDAYA_PUBLIC_ORIGIN`. Loopback HTTP is supported for local tests. The Worker issues encrypted links scoped to the method, actor, school, year and storage key. On each transfer the school checks current access. Upload completion verifies the content, writes a separate immutable copy and checks access again before committing the attachment. The Worker serves generated PDFs from private storage to authorized callers. A durable cleanup queue covers expired uploads, abandoned immutable copies and generated PDFs. Retired assets have a 30-day grace period and remain while a pending or failed renderer needs them.

The School object queues document work and allocates numbers inside its transaction. An alarm claims work under an expiring lease. The Rust [print adapter](crates/adapters/formats/src/print/mod.rs) escapes the selected fields, embeds approved images and requests a PDF through the Cloudflare Browser Run binding. Local rendering uses Chromium. Review layouts with staging examples before rollout.

The [template catalog](data/catalogs/document-templates.json) is pinned with the other baseline data. When rendering finishes the school checks both the claim and source version before attaching a PDF. Comment corrections keep the old publication visible until the revised document succeeds.

### Delivery and synchronization

Rust invitation links carry `b=1`. Email profile links use `/invite/{role}/{token}?b=1` and WhatsApp buttons append `{role}/{token}?b=1` to the approved base. School creation and ownership links use `/link?b=1#token=…`, keeping the token in the fragment. The marker selects the issuing API within the client environment. It grants no access.

School transactions persist inbox messages and delivery jobs. Platform tracks creation, ownership and profile invitations. After commit, the owning Durable Object publishes due jobs to Cloudflare Queues. Each message contains an opaque ticket and, for school deliveries, a school ID. Contact details, message text and invitation tokens stay out of the queue. Alarms publish future work, recover lost tickets and continue large batches. Cron still handles maintenance and invitation recovery.

The [queue consumer](apps/cloudflare/src/runtime/dispatch.rs) runs in the same Rust Worker. It asks the owner to claim the current job before sending. The school checks access, policy and current contact or device. The [delivery adapter](apps/cloudflare/src/runtime/providers.rs) calls Cloudflare Email, WhatsApp and FCM outside the object. A confirmed throttle allows a retry. An inconclusive send stops for inspection. Delivery receipts leave the issuer's invitation edit revision intact. Sign-in codes keep their synchronous path.

Before the first deployment, provision the two queues named in the target Wrangler configuration. Staging uses `edaya-staging-rs-notifications` and `edaya-staging-rs-notifications-dlq`. The consumer takes up to four messages per batch with zero configured batching delay and up to four concurrent batches. A failed queue operation gets four retries at five-second intervals. Check `dispatch.completed` for queue wait, processing time and outcome. Inspect `dispatch.publish_failed`, `dispatch.retry` and `dispatch.dead_letter` for failures. After fixing a processing failure, replay the original dead-letter message to the same environment's main queue. Stale tickets cannot claim a new attempt. Review uncertain provider outcomes before any manual resend.

Run `cargo xtask build fixtures && node tooling/cloudflare/dispatch-test.mjs` to exercise invitations, school notifications and throttling without cron or external providers. Live provider status and delivery callbacks are outside the standalone smoke test.

Identity projects language changes and revocation events to Platform with a retry queue. Platform keeps the account revision and queues each school copy, including memberships added after the language choice. A school uses its default if the account has no override. Platform activity and delivery details can lag their source school. Acknowledgements only retire the change that was actually delivered.

[The Rust import adapter](crates/adapters/formats/src/tabular/mod.rs) reads and writes CSV and spreadsheets. The school owns validation, revisions, resolutions and the durable import job. Spreadsheet parsing and document rendering run outside its transaction.

### Worker settings

[The example configuration](apps/cloudflare/wrangler.example.jsonc) has placeholder origins and a private bucket. The [staging configuration](apps/cloudflare/wrangler.staging.jsonc) is standalone. Supply credentials separately.

| Setting | Purpose |
| --- | --- |
| `EDAYA_ORIGINS` | List each trusted browser origin, including the port for local development. WebAdmin and WebApp must use distinct origins. Each gets its own HttpOnly session cookie on the API host. |
| `EDAYA_PLATFORM_BOOTSTRAP` | Optional private JSON secret with `subjectId` and `email` of a preverified operator from the issuer. Only used when the operator table is empty. Remove after setup. It cannot restore a disabled operator or overwrite existing settings. |
| `EDAYA_INVITATION_SECRET`, `EDAYA_FILE_SECRET` | Separate private keys shared only by the relevant services. Keep them out of source control. |
| `REQUIRE_PRIVILEGED_TOTP` | Set to `true` to require an authenticator for privileged accounts. |
| `EDAYA_PHONE_METHODS` | A JSON string listing `business` and `invitation` arrays of supported `sms` and `whatsapp` methods. Lists default to empty. Configure only routes supported by the private providers and issuer. |
| `EDAYA_DELIVERY_DETAIL_DAYS` | Optional positive number of days to retain detailed delivery trails. School alarms prune eligible detail while keeping summaries. |
| `EDAYA_EMAIL_PER_SECOND`, `EDAYA_WHATSAPP_PER_SECOND`, `EDAYA_PUSH_PER_SECOND` | Queued sends per second across schools. Initial settings are 10, 10 and 50 respectively. Tune them to the provider quotas. |

Browser requests use credentialed fetch. The API appends the unpadded base64url encoding of the trusted browser origin to the session cookie name. Each app requires a fresh sign-in after moving from the shared cookie. Ordinary sign-out ends only that session. Sign-out-all revokes every session for the account, including other apps and devices. Native bearer credentials and API-origin provisioning are unchanged.

The Worker expects SQLite-backed `IDENTITY_DB`, `SCHOOLS` and `PLATFORM` namespaces. From `apps/cloudflare` the normal build command is `worker-build --release --no-opt . --locked`. The local test feature enables synthetic data and local delivery capture for isolated client tests. Never deploy a fixture build.
