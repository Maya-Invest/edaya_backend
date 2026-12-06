# Rust backend on Cloudflare and standalone infrastructure

Architecture draft · 1 December 2026

Build one Rust application with two production deployments, **Cloudflare** and **standalone**. Standalone is the native release that developers run with Docker Compose and operators run on owned VMs. The laptop runs real PostgreSQL, S3 storage, a scheduler, and durable job workers. Developers can capture outbound messages locally or enable a real development provider for any one channel. Deploying that release to a VM changes endpoints, secrets, and operating settings.

## Deployment and stack

| Concern | Cloudflare | Standalone |
| --- | --- | --- |
| API | Rust Wasm Worker, `workers-rs`, Wrangler | Native Rust image, Axum, Tokio and Tower. A TLS reverse proxy fronts API replicas on VMs |
| School and Account | Separate Neon Postgres databases through the existing Hyperdrive bindings | Two databases on ordinary PostgreSQL, with independently configurable connection URLs. Compose supplies one persistent Postgres instance by default |
| Private files | R2, including signed client uploads and downloads | S3-compatible endpoint. Proposed Compose default is Garage with a persistent volume. A production deployment can point to its own S3 service |
| Schedule and queue persistence | D1 stores deadlines, revisions and leases. Cloudflare Queues buffers delivery | PostgreSQL stores schedules, queued jobs, attempts, leases and terminal outcomes. A dedicated jobs database can share the Compose Postgres instance or use its own endpoint |
| Job processing | Cron Trigger and Queue events invoke the shared Rust job engine | The native image runs independent `scheduler` and `worker` processes. Workers claim directly from PostgreSQL |
| Messaging | Existing Cloudflare Email, Africa’s Talking, WhatsApp and FCM adapters | SMTP or an email provider API, Africa’s Talking, Meta WhatsApp and FCM. Each channel selects its own adapter and credentials |
| PDF rendering | Existing Browser Run integration | Gotenberg over HTTP. Compose runs the renderer locally |

Give the School, Account and jobs databases separate connection settings. Configure the S3 endpoint, bucket and credentials independently of those databases and of the four delivery adapters. A VM installation can use its own Postgres and S3 or point the same native release at Neon and R2.

Garage is a proposed S3 implementation. Qualify EDaya’s signed PUT/GET, HEAD, bounded reads, delete, CORS, and metadata checks against Garage and R2. Configure the public signing origin separately from the internal Docker endpoint so browsers and phones can reach the signed URL with the correct host. [Private-file contract](../reference/private-file-foundations.md), [Garage S3 compatibility](https://garagehq.deuxfleurs.fr/documentation/reference-manual/s3-compatibility/), [Garage deployment](https://garagehq.deuxfleurs.fr/documentation/quick-start/), [Gotenberg](https://gotenberg.dev/docs/getting-started/installation).

## Shared code and host boundaries

```mermaid
flowchart TD
    CF["Cloudflare host · fetch, cron, queue events"] --> Core["Rust · School, Account, authorization and job engine"]
    Native["Standalone host · api, scheduler, worker"] --> Core
    Core --> Ports["Storage, scheduling, queue and delivery interfaces"]
    Ports --> Managed["Cloudflare adapters · Neon, R2, D1, Queues and providers"]
    Ports --> Owned["Standalone adapters · PostgreSQL, S3, SMTP and provider APIs"]
```

Keep `apps/cloudflare` and `apps/standalone` as composition roots. They supply I/O to the same Rust crates for school workflows, authorization, account, jobs and HTTP contracts. The jobs crate owns handler registration, message versions, retry decisions and completion rules. The host supplies the timer, store, queue and execution lifecycle. CI builds the native artifact independently of the Workers SDK. Use Serde for wire types, `tracing` for correlated logs, and `tokio-postgres` for shared SQL with Worker sockets or native TLS pools. Verify both targets with the same use-case fixtures. [Repository boundaries](../../AGENTS.md), [Cloudflare’s supported Rust crates](https://developers.cloudflare.com/workers/languages/rust/crates/).

Retain the School and Account ownership boundaries, actor-scoped reads, authorization inside write transactions, and the existing OpenAPI contract used by web and Flutter. Preserve browser sessions, native renewal, JWKS, MFA, revocation and machine keys while moving authentication. Standalone uses its Account database for durable identity state and supplies local implementations for any required auth storage. Keep the current migration journals authoritative during the transition. [Account contract](../reference/central-identity.md), [client workflow](../reference/cross-repo-workflow.md).

## Schema migrations

Use **Refinery** for new PostgreSQL migration histories, starting with standalone jobs. Authors write each schema change explicitly. **Barrel** can express routine changes such as creating a table or adding a column in Rust. Use versioned SQL files for backfills and PostgreSQL-specific features such as a partial index on runnable jobs. Refinery embeds both forms in one native migration command and records which versions it applied. Application queries continue to use `tokio-postgres`. [Refinery migration formats](https://docs.rs/refinery/latest/refinery/macro.embed_migrations.html), [Barrel schema builder](https://docs.rs/barrel/latest/barrel/).

Run migrations once per release, before rollout, from CI or a one-shot Compose service with a direct PostgreSQL connection. The same native runner can target Neon or ordinary PostgreSQL for any schema Refinery owns. Keep Barrel in the migration tool and pin its version. Its latest published release is 0.7.0 from November 2021. When upgrading the builder, check that previously released migrations still produce the same SQL and checksums. [Barrel release history](https://docs.rs/crate/barrel/latest), [Refinery runner](https://docs.rs/refinery/latest/refinery/struct.Runner.html), [current release workflow](../../.github/workflows/_migration.yml).

| Target | Proposed migration owner |
| --- | --- |
| School Postgres, on Neon or standalone | Keep the current School SQL history, journal repair and post-migration schedule seeding. [School runner](../../tooling/repo/db/school/lib/apply-school-migrations.ts), [schedule seeding](../../package/adaptor-postgres/src/lib/migrate.ts) |
| Account Postgres, on Neon or standalone | Keep the distinct Better Auth and Account migration histories in their current execution order. [Identity runner](../../tooling/repo/db/identity/migrate.ts) |
| Standalone jobs Postgres | Refinery owns this database from its first migration. Start with a Barrel migration for the jobs table and a SQL migration for its claim index. |
| Cloudflare scheduler D1 | Continue applying its SQLite SQL files through Wrangler. The Cloudflare release owns this step. [Scheduler migrations](../../apps/api/scheduler-migrations/), [D1 migration workflow](https://developers.cloudflare.com/d1/reference/migrations/) |

Validate the jobs migrations with a fresh install, an upgrade with queued work, and a second run that applies zero migrations. Exercise two competing job workers against the resulting schema. Drizzle remains the sole migration owner for School and Account during coexistence. A later handover requires a verified baseline for new installs and existing databases, including journal repair, migration order and seeding, before Refinery takes ownership of future versions.

## Durable jobs on standalone

1. **Record intent with the business change.** The owning database commits the mutation and a uniquely identified scheduling or outbox record in the same transaction. A publisher copies that reference and revision to the jobs database and marks it published after success. Retrying that handoff is safe across database connections. Cancellation and rescheduling carry newer revisions so replay cannot revive stale work.
2. **Enqueue due work.** The standalone scheduler atomically advances a recurring schedule and inserts a queue row for its unique occurrence in the jobs database. It also recovers unpublished intent. The Cloudflare host keeps the current five-minute D1 tick and versioned queue references so idle ticks can leave Neon asleep.
3. **Claim and execute.** Native workers use a short PostgreSQL transaction with `FOR UPDATE SKIP LOCKED` to claim due rows and persist an expiring lease. They release the transaction before running handlers. Each completion, retry or renewal checks lease ownership. A crashed worker’s job becomes claimable after expiry. Persist retry deadlines, bounded attempts and exhausted jobs for inspection and replay. [PostgreSQL row locking](https://www.postgresql.org/docs/current/sql-select.html#SQL-FOR-UPDATE-SHARE), [EDaya scheduler contract](../reference/job-scheduler.md).
4. **Make redelivery safe.** Handlers reload authoritative business state and use stable effect IDs and receipts. A worker can crash after committing an effect and before completing its queue row. A second worker must recognize the existing result. For external sends, record the attempt before submission and reuse the provider idempotency key where supported. If a crash leaves the result uncertain, reconcile the recorded attempt before resending. [Command execution](../reference/command-execution.md), [delivery semantics](../architecture/notification-router.md).

This design uses one Postgres installation for local development and scales worker processes independently of API replicas. The queue survives stopping every application process. Operators need the same inspect, replay, pause and reconcile operations on both deployments.

## Messaging by environment

| Channel | Local capture | Provider development | Standalone production |
| --- | --- | --- | --- |
| Email | SMTP to Mailpit, with a local inbox | Development SMTP relay or provider test account | Configured SMTP relay or email API |
| SMS | Capture destination and rendered message in a development inbox | Africa’s Talking sandbox and simulator | Configured live SMS route and sender |
| WhatsApp | Capture template, locale and parameters | Meta test business number and test recipients | Configured business number and approved templates |
| FCM | Capture the push payload against a test installation | Separate Firebase development project and registered test device | Production FCM project and credentials |

Select delivery per channel independently of the host. For example, a developer can test a real FCM push while email, SMS and WhatsApp stay in local capture. Keep the existing OTP, invitation and business-notification policies, including their distinct recipients and timing. Limit message previews and OTP capture to private development tooling. Keep production credentials and delivery receipts separate from test traffic. [Current messaging policy](../architecture/notification-router.md), [Mailpit](https://mailpit.axllent.org/docs/install/docker/), [Africa’s Talking sandbox](https://help.africastalking.com/en/articles/1170660-how-do-i-get-started-on-the-africa-s-talking-sandbox), [WhatsApp test setup](https://developers.facebook.com/documentation/business-messaging/whatsapp/get-started), [FCM HTTP v1](https://firebase.google.com/docs/cloud-messaging/send/v1-api).

## Build order and acceptance

1. **Deliver one standalone workflow first.** Start Compose with the native API, scheduler, worker, Postgres, Garage and Mailpit. Create a due school notification through an authenticated API call, stop the worker, restart it, and find the email in Mailpit with one logical delivery receipt. Run the scenario with outbound internet blocked after images are pulled. This demonstrates independent compute, storage and delivery processing.
2. **Exercise storage and the other channels.** Upload and download a private file through a real client using signed URLs. Restart the stack and read it again. Run SMS, WhatsApp and FCM against capture adapters, then enable each development provider individually and verify its receipt or device outcome.
3. **Prove Cloudflare parity.** Run the same handler and contract tests against the Worker, Neon, R2, D1 and Queues. Exercise duplicate delivery, worker failure after a committed effect, lease expiry, cancellation, retry exhaustion and missed schedule publication on both deployments. Verify an idle Cloudflare tick leaves both Neon databases unopened.
4. **Qualify standalone for production on owned VMs.** Use the same native image with configured endpoints and real delivery credentials. Exercise login and renewal, a protected school command, PDF rendering, and recovery with two competing workers. Verify TLS, secret injection, readiness, graceful shutdown, queue backlog and age monitoring, and a restore of the School, Account, jobs and object stores followed by reconciliation. Use persistent volumes for development and a deployment-specific backup and replication plan on VMs.
5. **Migrate by capability.** Compare Rust and TypeScript responses for a real protected read such as `POST /core/entities/academic-years/list`. Give each write path and scheduler one active owner during rollout. Preserve route and message compatibility while rollback remains possible. Before transferring a live scheduler, pause dispatch, account for in-flight leases and uncertain sends, backfill pending work and cancellations from their authoritative stores, then reconcile before resuming.
