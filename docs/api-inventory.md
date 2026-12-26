# API cutover dependency inventory

**2026-12-23 UTC · Before cutover · Hold release and deletion.** Staging has two
active APIs. Production still serves the legacy API. Neither a clean production
start nor provider readiness has been verified. This is a redacted baseline
for local rehearsal and later infrastructure review. It grants no live approval.

Evidence tags apply to each row on the snapshot date.

- **CF** — Cloudflare account and zone metadata, including Worker bindings,
  schedules and the latest deployment record. The account fingerprint matched
  all four GitHub environment fingerprints in `edaya_infra` at `29f1634`
  (2026-12-20 baseline). That older inventory reported a connector mismatch
  and different production names on main. Recheck the actual release account.
- **N** — Neon project, branch, compute and function trigger metadata.
- **Source** — Rust `8913ef1`, Svelte `88ec0c8`, Flutter `257d28f` and the archived
  backend's default branch. Configurations describe intent. Match deployed
  versions to signed-off revisions and CI receipts separately.

**Retain** protects an existing dependency. **Create** requires a fresh,
isolated asset after approval. **Legacy-only candidate** requires proof of
exclusive ownership before retirement. **Unresolved** blocks removal of that
asset. Any unresolved dependency needed for safe traffic, processing or
recovery also blocks the affected release. Owners below are responsible teams
to contact. They must confirm authority and other consumers.

## Routes and deployment owners

All three observed API Workers have a five-minute cron, active scheduler,
all three pause flags false and workers.dev and preview URLs disabled (CF).
Zone routes were empty. Proxied API DNS records matched the custom domains
below plus Spark. Recheck aliases before every change.

| Host and environment | Observed Worker and latest deployment source | Owner and disposition |
| --- | --- | --- |
| `staging.api.edayaplus.com` | `edaya-api-staging`, dashboard Dec 16 (CF) | API release team retains host for Rust. Legacy Worker and cron are legacy-only candidates. |
| `api.edayaplus.com` | `edaya-api-prod`, API Nov 23 (CF) | Same host retention and legacy-only candidate status in production. |
| `staging.api-rs.edayaplus.com` | `edaya-staging-rs`, Wrangler Dec 22 (CF) | Rust team retains Worker and schedule. Temporary host unresolved until old clients and links are accounted for. |
| `api-rs.edayaplus.com` | Production config only, no matching domain, DNS record or Rust production Worker observed (Source, CF) | Rust team to create `edaya-production-rs-v2` for the canonical host. Leave the temporary name unbound and verify old-client recovery. |
| `staging.app`, `staging.admin`, `app`, `admin` under edayaplus.com | `edaya-webapp-staging`, `edaya-webadmin-staging`, `edaya-webapp-prod`, `edaya-webadmin` respectively (CF) | Retain Svelte Staff and Admin in both environments. Keep invitation landing pages on app hosts. |
| `staging.staff`, `staging.admin-dart`, `staging.guardian` | `edaya-staging-staff`, `edaya-webadmin-dart-staging`, `edaya-staging-guardian` (CF) | Retain Flutter web workers. Verify publisher ownership, especially the separate `edaya-staging-admin` script. Retain other web scripts and the public website. |
| `staging.api.spark`, `staging.app.spark` | `edaya-spark-api-staging`, `edaya-spark-app-staging` (CF) | Spark team retains both and `edaya-spark-student-web-staging`. Check the integration below before changing staging. |

**Retain** [archived legacy source](https://github.com/Maya-Invest/edaya_backend_legacy).
Its `deploy.yml` historically ran migration and deployment on staging/main.
The archive flag cannot establish which revision runs today. Freeze dashboard,
API, CLI, automation and rollback writers. [Rust releases](ci.md) and Svelte
`deploy.yml` publish on staging/main and support manual dispatch. Flutter
app deploy workflows can also publish on matching pushes. Review effective
targets and hold triggering branch updates, reruns and maintenance.

## Legacy stores and consumers

CF settings joined by binding ID to Hyperdrive, D1 and KV, and by queue name to
producer and consumer lists. Hyperdrive origin host matched the Neon compute
and branch (N). Each row is a **legacy-only candidate** for the named owner.

| Binding and owner | Staging Worker | Production Worker |
| --- | --- | --- |
| HYPERDRIVE · school DB team | `edaya-school-staging` → EDaya / staging | `edaya-school-production` → EDaya / production |
| HYPERDRIVE_AUTH · identity DB team | `edaya-identity-staging` → EDaya Identity / staging | `edaya-identity-production` → EDaya Identity / production |
| AUTH_KV · identity | `edaya_auth_kv_staging` | `edaya_auth_kv_production` |
| SCHEDULER_DB · scheduler | D1 `edaya-scheduler-staging` | D1 `edaya-scheduler-production` |
| CRON_JOBS · scheduler | `edaya-cron-jobs-staging`, producer and consumer `edaya-api-staging` | `edaya-cron-jobs-prod`, producer and consumer `edaya-api-prod` |

- Both **EDaya** and **EDaya Identity** serve both environments. Each has
  production as default and staging as its child, one read-write compute per
  branch, no other active branch listed and no Neon function triggers on
  either branch. Treat both projects as legacy-only candidates under their DB
  teams. Disabling staging cannot release either project.
- **Unresolved** for both DB teams (Source, N). Archived `_migration.yml` uses
  separate staging and production database and auth database URLs. Its CLI
  supports school and identity maintenance and remote smoke runs. Rust's old
  staging account export and social audit used direct psql access. Exclude
  export, copy, reset and import paths from rehearsal. Seven-day compute
  log field names did not expose client identity. Require owners to check
  direct and pooled clients, recoverable branches, external integrations,
  replicas, backups, database cron, CI schedules and operator scripts with
  connection history. No live SQL or application logs were read.
- **Retain** Edaya Spark, both branches and both Spark Hyperdrives (CF, N).
  `edaya-spark-staging` joins to Spark staging. The destination of
  `edaya-spark-production` remains unresolved. Exclude all Spark assets.

## Rust provisioning and storage gaps

Compare the [staging](../apps/cloudflare/wrangler.staging.jsonc) and
[production](../apps/cloudflare/wrangler.production.jsonc) manifests at the
selected revision. CF and Source support these decisions.

| Resource and owner | Staging | Production |
| --- | --- | --- |
| R2 · storage team | **Retain** shared `edaya-staging`. Legacy names it via R2_BUCKET_NAME and S3 credentials. Rust binds FILES. Preserve all objects, including `rust/v2/`. Prefixes alone confer no access boundary. | **Unresolved** legacy `edaya-production` and its S3 clients. **Create** private FILES bucket `edaya-production-rs-v2`, absent from listing. Retain unrelated development and backup buckets. |
| SQLite Durable Objects · Rust | **Retain** all 13 namespaces, including three old unbound classes School, Platform and Identity. Match namespace IDs before reuse. | **Create** ten isolated namespaces with the new Worker and its own migration history. None observed for v2. |
| NOTIFICATION_JOBS · Rust | **Retain** `edaya-staging-rs-notifications`, produced and consumed by `edaya-staging-rs`, and `edaya-staging-rs-notifications-dlq` with no consumer listed. | **Create** absent `edaya-production-rs-v2-notifications` and `edaya-production-rs-v2-notifications-dlq`. The v2 Worker owns production and consumption on the main queue and a five-minute schedule. |
| Browser rendering and email · platform | **Retain** BROWSER and EMAIL on both staging APIs and legacy production. | **Create** bindings for v2. Quotas, sender authorization and recipient controls unresolved. |

Active staging classes are `PlatformV2`, `SchoolV2`, `Account`, `Identifier`,
`SchoolYear`, `SchoolFinance`, `SchoolNotifications`, `SchoolAnalytics`,
`Conversation` and `DeliveryLimiter`. Production substitutes `Platform` and
`School` for the two V2 names. Verify retry and dead-letter routing, queue
depth, oldest message, pending uploads and production emptiness separately.
No staging or legacy data, queues or secrets may populate production.
Start production with API, scheduler and jobs paused and no demo access.

## Release blockers and pause checks

1. **Identity and access owners · both environments (CF, Source).** Retain
   staging signing, file and invitation keys. Create separate production keys,
   issuer, audience and private first-operator input. Resolve legacy auth,
   directory, account encryption, storage and CI credential consumers before
   revocation. Names alone cannot prove validity or isolation. At baseline
   Rust uses temporary origins. Align public origin, issuer, audience,
   discovery, browser allowlists and [Apple return URL](social-auth.md)
   `/auth/edaya/social/callback/apple` where enabled. Keep both providers
   disabled on staging. Verify OTP, invitation fragments and fresh sign-in. Staging
   Rust omits staging.staff and staging.guardian from allowed origins. Verify
   intended clients and remove unowned origins before enabling access.
2. **Spark and messaging owners · unresolved (CF, Source).** Spark staging's
   EDAYA_API_ORIGIN and both Spark web PUBLIC_AUTH_URL settings reference
   canonical staging. Legacy staging and Spark bind EDAYA_SPARK_RESOLVE_SECRET.
   Rust staging lacks that binding. The [operation review](durable-objects/operations.csv)
   records 404 for POST `/internal/edaya-spark/resolve-guardian` and GET/POST
   `/auth/edaya/whatsapp/webhook` on the historical baseline. The staging
   owner confirmed Spark is unused. Keep it offline until separately
   qualified. Verify callers have stopped before transfer. Do not add the
   resolver secret, migrate Spark or delete its resources. The candidate
   implements the [canonical WhatsApp callback](cutover.md#whatsapp-callback).
   Confirm provider registration and reconcile legacy attempts before switching. Retain shared Cloudflare Email, WhatsApp and
   Firebase push services. Verify environment-specific credentials, approved
   templates, senders, quotas and controlled receipt. Legacy production lacks a
   listed FCM service account. Rust production's business phone list was empty
   at baseline. Keep SMS disabled despite historical credential names.
3. **Operations · both environments (CF, Source).** Close canonical and
   alternate HTTP paths, service bindings and internal writers. Include
   registration, login, synchronous OTP, invitation redemption, webhooks,
   integrations, payment retries, signed uploads and in-flight requests.
   Stop both schedulers and consumers independently. Account for Durable
   Object alarms, outboxes, projection retries, dead letters, provider retries,
   private staging seed/reset, direct storage and DB tools. Inspect
   [entrypoints](../apps/cloudflare/src/runtime.rs) and verify pause behavior
   with synthetic checks. A 503 alone cannot prove silence. Count pending
   work, reconcile uncertain effects and preserve queues. After a possible
   Rust write or send, recover against those same stores.

## Repeat before rehearsal, promotion and retirement

1. Record UTC, environment, revision, owner and account match. Using GET only,
   page through Cloudflare scripts, custom domains, zone routes, DNS, script
   settings, subdomain flags, deployments and schedules. Compare binding names
   and IDs privately against Hyperdrive configs, queues and their producers
   and consumers, D1 databases, KV namespaces, R2 buckets and object namespaces.
   Review new consumers regardless of name. Record denied or incomplete reads
   as unresolved. Never save raw settings or credentials.
2. List Neon projects, branches, endpoints and triggers. Join origin hosts
   privately and repeat the direct-client review above. Compare GitHub archive
   status, deployment sources, manual jobs and provider registrations. Record
   only redacted changes for future Terraform review. No state work here.
3. Match each expected binding to one verified resource in the right
   environment. For example, an absent production queue blocks release.
   An unknown reader of the old bucket blocks its deletion. Keep legacy
   resources disabled for seven full days after successful production promotion,
   then recheck exclusive ownership, silence and shared consumer health.
   Require separate approval of the exact deletion list.

This pass used metadata reads and source inspection only. It changed no
provider resources, invoked no application endpoints and sent no messages.
