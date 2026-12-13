# EDaya Rust backend

This project targets the [V1 compatibility goal](compatibility/V1.md) for the existing Admin and Staff web apps and Guardian and Teacher mobile apps. The [compatibility report](compatibility/STATUS.md) describes the four paired journeys, the wider client tests and the limits of the local evidence.

## Backend performance

Read the [performance findings](performance/README.md) or open the [interactive comparison](performance/index.html) for staff webapp, mobile client and HTTP results. The [benchmark guide](benchmarks/README.md) explains the fixtures, measurements and repeatable commands.

## Standalone staging release

[Staging instructions](STAGING.md) cover the local release, private configuration and optional one-time identity copy. Run `bun run staging:dry-run` for a standalone build and local smoke test. No sibling repository, Cloudflare credentials, Docker or PostgreSQL is needed for that command.

The production Worker exports Rust implementations of Identity, Platform and School. `worker-build` generates the JavaScript module that loads WebAssembly. No handwritten JavaScript or TypeScript handles production requests. The TypeScript files under `bindings/` and the pinned sibling imports are comparison tools. They are excluded from the staging Worker.

## Demo schools

With Node 22 on your PATH and the build tools below installed, run these commands in this repository.

```sh
bun install --frozen-lockfile --ignore-scripts
bun run seed:local
```

Leave the command running. Choose localhost on port 9999 in the staff webapp or mobile developer settings. Android emulators use `http://10.0.2.2:9999`. This loopback server uses disposable databases. Restarting restores both demo schools. If the Rust source has not changed since the last successful fixture build, restart immediately with `node tests/client-worker.mjs local-demo 9999 --demo-ci`.

| Client | Local sign-in email |
| --- | --- |
| Staff webapp (owner) | `a.kone@ecole-ci.edaya.dev` |
| Teacher | `a.toure@ecole-ci.edaya.dev` |
| Guardian | `m.kone@mail.ci` |

Request an email code in the app. The local test mailbox writes codes to `.local/app-integration/local-demo/otp.jsonl`. Keep this file private. All outbound delivery is captured locally. For persistent data on the published Rust API, follow [Staging demo schools](STAGING.md#staging-demo-schools).

## Run checks

See [Rust Worker CI and releases](CI.md) for branch checks, PR validation, deployment environments and guarded staging maintenance.

Use Rust 1.92 or later with rustfmt, Clippy and the wasm32-unknown-unknown target. The native tests and architecture checks run without a Cloudflare account or a sibling checkout.

```sh
python3 scripts/verify.py
cargo fmt --all --check
cargo clippy --workspace --locked --all-targets -- -D warnings
cargo test --locked --workspace
cargo clippy --workspace --locked --target wasm32-unknown-unknown --all-features -- -D warnings
cargo build --locked --release --target wasm32-unknown-unknown
```

### Full client integration

The [standalone client results](compatibility/CLIENT_INTEGRATION.md) describe the tested revisions, the frontend fixes and the coverage checks.

Use Node 22, Bun, Playwright Chromium, worker-build, rsync and the mobile project's Flutter SDK. Prepare the two client checkouts with installed dependencies and their generated clients. The runners read `../edaya_frontend` and `../edaya_mobile`. They build the Rust Worker and run the clients without a checkout, database, credentials or server from the TypeScript backend.

```sh
bun install --frozen-lockfile --ignore-scripts
bun run check:v1
```

The mobile runner executes the API, Guardian and Teacher registries on independent Workers, followed by the client's evidence validator. The web runner uses the frontend's suite registry for Admin, Staff, the seeded demo and focused journeys, then invokes the client's coverage command. The live Staff build uses the frontend’s combined shell query, while suites with HTTP mocks use the default build. A failed suite causes a nonzero exit. Each runner continues through the remaining suites. Run one command at a time.

Admin, availability, onboarding and the staff matrix each start a fresh Worker with a private mailbox. This keeps a suite's invitation claims and test clock from affecting the next suite. The isolated browser tests share a separate Worker. Only the demo and the focused suites that require seed data share the demo Worker.

- `bun run integration:mobile` and `bun run integration:web` build and test one client.
- After `bun run build:fixtures`, use `bash scripts/mobile_suites.sh guardian_v2` or `python3 scripts/browser_suites.py webadmin` for a focused run.
- `bun run check:clean` packages the production configuration with Wrangler's dry run and tests first-operator setup, TOTP and settings persistence through the frontend transport.

The default runners stage private client copies under `.local/app-integration` and print the paths. Generated files, screenshots and reports stay in those copies. To reuse a private directory under `.local/app-integration`, set `EDAYA_MOBILE_ROOT` or `EDAYA_FRONTEND_ROOT` to its absolute path. The runner writes to that directory. Paths outside this location are treated as sources for a fresh copy. Preserve the Flutter package configuration and relative package paths in mobile copies.

The HTTP server runs on loopback with disposable Identity, Platform and School Durable Objects and local R2. The checked-in synthetic dataset in `tests/demo-ci.json` initializes two schools through `tests/client-school.mjs` and the fixture-only SQLite loader. The fixtures capture outgoing mail and phone codes, provide a test clock and control MFA policy. Keep `.local/app-integration` private. It may contain sign-in codes, invitation links and test account details. Several browser scenarios supply their own HTTP responses.

### Optional reference comparisons

The historical `reference:*` scripts and `check:paired` run comparisons with the [pinned revisions](compatibility/baseline.json) of all three sibling repositories. They require those checkouts. Production, staging, native checks, `check:v1` and the full client integration runners are independent of these comparisons.

## Architecture

| Component | Responsibility |
| --- | --- |
| `crates/domain` | Typed identifiers, enrollment transitions, attendance state, guardian profile data and effective school policy |
| `crates/authorization` | Principal binding, school and year scopes, relationship checks and platform grants |
| `crates/application` | Use cases and storage ports |
| `crates/http` | Bearer verification, request parsing, response projection and HTTP errors |
| `crates/identity` | Sign-in, challenges, MFA, account security, session lifecycle and the account storage port |
| `crates/formats` | Bounded CSV and XLSX handling and printable HTML from approved document fields |
| `crates/sqlite` | Transaction-scoped port implementations, SQL schema and initial data import |
| `src/runtime.rs` | Worker entry point, object routing, SQLite driver and transaction boundary |

[The CI workflow](.github/workflows/verify.yml) checks the locked Cargo dependency graph and runs the native tests and Wasm build. Run `cargo test --locked -p edaya-domain` to exercise business rules without a Worker or database.

### Storage and runtime

A `School` Durable Object owns all years of one school. Year identifiers scope classes, enrollments and reads. A promotion closes the previous enrollment and opens the next one in a single transaction. The unique active-enrollment index and the capacity check also share this boundary. The tests inject a failure between the two writes and race two requests for a single seat. Splitting years across objects would require coordinating these commits.

Student directory pages and report rosters use French ordering. The database stores [ICU sort keys](https://docs.rs/icu_collator/2.4.1/icu_collator/struct.CollatorBorrowed.html#method.write_sort_key_to) for students and class labels. Recompute the keys for all existing rows in the same migration when changing collation data or options.

A separate `Platform` Durable Object owns the operator directory, organization and school projections and reporting facts. The tests initialize the platform and existing schools with isolated fixtures. Staff can also create an empty school or submit the full wizard with an accepted invitation. The Worker resolves the primary contact through the Identity object. The platform reserves the invitation and school ID, then the school commits its owner, calendar, curriculum, permission bindings, invitation queue and receipt together. Only then does the platform publish membership and consume the invitation. An interrupted request can be retried with its original IDs and payload. An abandoned reservation after an ambiguous failure currently needs that retry.

The [published dataset and roles](compatibility/onboarding.json) come from the pinned backend. Run `bun scripts/onboarding.ts` to regenerate them with the sibling checkout. The current guard limits a single template submission to 100,000 generated class, offering and chapter progress rows. Large schools and custom datasets still require load and compatibility tests. The platform accepts versioned usage, delivery and failure updates from schools. Spark policy changes retain the pinned service restriction. Migrating existing tenants is outside V1.

School requests read a policy snapshot from the Platform object. Each School object verifies the user and the school on that snapshot before applying it. A sequential request after suspension is denied, with exceptions for discovery and capabilities. The extra lookup through one central object needs load testing. A suspension that races an in-flight school transaction can take effect after that transaction has already started.

The `Identity` Durable Object stores the account directory, verified identifiers, MFA, OTP challenges, revocation state and a separate encrypted ES256 signing key. It issues opaque browser and native credentials. The school API verifies signed access tokens and their session status through the object. The [HTTP adapter](src/runtime/identity.rs) restricts public methods explicitly. The SQL transaction completes before outbound deliveries.

School creation and ownership invitations use a dedicated `EDAYA_INVITATION_SECRET`. The Worker coordinates identity checks, preparation and acceptance over private object calls. Scheduled maintenance resumes unfinished work and delivers pending messages. An uncertain send is retained for review.

During an ownership transfer the Platform object reserves the change. The School object records the new owner and membership changes with a receipt. The Platform object then updates the directory and revokes support grants. A retry or scheduled event finishes a reserved transfer after an interrupted response. This is a recoverable sequence across two objects. The school can reflect the change before its directory projection. Owner grants are derived on each request from the live school and pinned permission catalog.

For profile invitations the school stores the invitation and encrypted delivery token in the registration transaction. A versioned projection indexes keyed contact digests in Platform. A School alarm retries interrupted projection writes. The Rust delivery adapter sends email and enabled phone templates. The public Guardian inbox selects invitations by verified contact. The school checks that contact again before accepting the invitation.

The Identity object stores teacher code digests. It activates a code only after delivery acceptance. Login checks teacher eligibility with Platform and the appropriate School object. Access tokens use a separate teacher audience and carry a school and teacher scope.

### Attachments and documents### Attachments and documents

Configure a private R2 bucket named `FILES`, a secret `EDAYA_FILE_SECRET` of at least 32 bytes and the public HTTPS API origin in `EDAYA_PUBLIC_ORIGIN`. Loopback HTTP is supported for local tests. The Worker issues encrypted links scoped to the method, actor, school, year and storage key. On each transfer the school checks current access. Upload completion verifies the content, writes a separate immutable copy and checks access again before committing the attachment. The Worker serves generated PDFs from private storage to authorized callers. A durable cleanup queue covers expired uploads, abandoned immutable copies and generated PDFs. Retired assets have a 30-day grace period and remain while a pending or failed renderer needs them.

The School object queues document work and allocates numbers inside its transaction. An alarm claims work under an expiring lease. The Rust [print adapter](crates/formats/src/print.rs) escapes the selected fields, embeds approved images and requests a PDF through the Cloudflare Browser Run binding. The local comparison suite uses the original presentation adapter and Chromium. The standalone templates have a separate layout and need visual review with real staging examples.

The [template catalog](compatibility/document-templates.json) is pinned with the other baseline data. The [workflow report](compatibility/STATUS.md) distinguishes document content checks from rendering checks. When rendering finishes the school checks both the claim and source version before attaching a PDF. Comment corrections keep the old publication visible until the revised document succeeds.

### Delivery and synchronization

The school transaction writes personal inbox messages and a durable delivery queue. Before calling a provider, the alarm checks current access, the school policy and the selected contact or device. An explicit refusal before acceptance allows another attempt. An inconclusive send stops for inspection. The [delivery adapter](src/runtime/providers.rs) calls Cloudflare Email, WhatsApp and FCM. Its preview uses the local message catalog. Live provider status and delivery callbacks are outside the standalone smoke test.

Identity projects language changes and revocation events to Platform with a retry queue. Platform keeps the account revision and queues each school copy, including memberships added after the language choice. A school uses its default if the account has no override. Platform activity and delivery details can lag their source school. Acknowledgements only retire the change that was actually delivered.

[The Rust import adapter](crates/formats/src/lib.rs) reads and writes CSV and spreadsheets. The school owns validation, revisions, resolutions and the durable import job. Spreadsheet parsing and document rendering run outside its transaction.

### Worker settings

[The example configuration](wrangler.example.jsonc) has placeholder origins and a private bucket. The [staging configuration](wrangler.staging.jsonc) is standalone. Supply credentials separately.

| Setting | Purpose |
| --- | --- |
| `EDAYA_PLATFORM_BOOTSTRAP` | Optional private JSON secret with `subjectId` and `email` of a preverified operator from the issuer. Only used when the operator table is empty. Remove after setup. It cannot restore a disabled operator or overwrite existing settings. |
| `EDAYA_INVITATION_SECRET`, `EDAYA_FILE_SECRET` | Separate private keys shared only by the relevant services. Keep them out of source control. |
| `REQUIRE_PRIVILEGED_TOTP` | Set to `true` to require an authenticator for privileged accounts. |
| `EDAYA_PHONE_METHODS` | A JSON string listing `business` and `invitation` arrays of supported `sms` and `whatsapp` methods. Lists default to empty. Configure only routes supported by the private providers and issuer. |
| `EDAYA_DELIVERY_DETAIL_DAYS` | Optional positive number of days to retain detailed delivery trails. School alarms prune eligible detail while keeping summaries. |

The Worker expects SQLite-backed `IDENTITY_DB`, `SCHOOLS` and `PLATFORM` namespaces. The normal build command is `worker-build --release --no-opt . --locked`. The local test feature enables synthetic data and the reference bindings for isolated client tests. Never deploy a fixture build.
