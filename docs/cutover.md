# Rust API provisioning and recovery

**Hold live changes.** These offline checks exercise synthetic resources.
The [dependency inventory](api-inventory.md) lists unverified consumers,
Spark integration and WhatsApp webhook ownership. Resolve every critical
dependency before switching. Never import accounts, objects or pending work
from a different store.

Before withdrawing a temporary host, follow the [mobile transition checks](mobile-upgrades.md).
Keep each minimum disabled until the release owner verifies availability for that audience.

## Compare the plans

Run each pair separately. No credentials are required.

```sh
cargo xtask plan staging
cargo xtask provision staging --dry-run testing/backend/fixtures/provision-staging.json
cargo xtask plan production
cargo xtask provision production --dry-run testing/backend/fixtures/provision-production.json
cargo test --locked -p xtask --test provision
```

The plans include the trusted browser list, landing pages, callback,
template events, ten class bindings, queue retry policy and secret names.
The inventory fixtures model already verified inputs solely for simulation.
The dry run prints missing resources in prerequisite order. Its `after`
object is a synthetic inventory for another dry run. It is ineligible for
deployment. The tests replay a partial installation, refuse conflicts and
verify that a complete repeat creates nothing.

| Item | Staging | Production |
| --- | --- | --- |
| Canonical API, issuer and audience | `https://staging.api.edayaplus.com` | `https://api.edayaplus.com` |
| Worker | Retain `edaya-staging-rs` | Create `edaya-production-rs-v2` |
| FILES | Retain private shared `edaya-staging` and all contents | Create private `edaya-production-rs-v2` |
| DLQ | Retain `edaya-staging-rs-notifications-dlq` | Create `edaya-production-rs-v2-notifications-dlq` |
| NOTIFICATION_JOBS | Retain `edaya-staging-rs-notifications` | Create `edaya-production-rs-v2-notifications` |
| SQLite namespaces | Retain all 13, including three unbound v1 classes | Create ten via the reviewed v1 Worker migration |
| Invitation landing | `https://staging.app.edayaplus.com` | `https://app.edayaplus.com` |
| Delivery | Cloudflare Email, WhatsApp OTP, profile invitations and business templates, FCM push | Same enabled uses with separately verified credentials |
| Initial admission | API, cron, alarms and jobs paused | Same, with no seed entrypoint or fixture transport |

### Reconcile a real inventory

1. Under the approved environment owner, refresh the [read-only checks](api-inventory.md#repeat-before-rehearsal-promotion-and-retirement).
   Match account, environment, actual namespace IDs, class history, Worker
   version and every queue producer and consumer. Verify private bucket
   access, Browser Run, sender, approved languages and templates, FCM project,
   callback registrations, trusted origins and operator ownership. Confirm
   production remains empty and isolated. An unexpected resource, consumer,
   missing staging namespace or absent key stops the procedure.
2. Record the redacted observations using the fixture field names. Set each
   `verified` value only from independent evidence and mark each credential's
   environment. Follow the [social binding checks](social-auth.md#before-a-cutover-upload)
   for both conditional credentials, including explicit disabled states.
   A resource is either the exact owned descriptor or the literal
   `"absent"` after verified absence. Omission, uncertain ownership or an
   existing Worker missing a dependency fails reconciliation. Keep IDs and
   credentials out of the report. Run the same dry run on this input.
3. Only after explicit approval, provision just the listed production resources
   using the pinned Wrangler CLI in `tooling/cloudflare/node_modules/.bin`.
   Run `wrangler r2 bucket create edaya-production-rs-v2` for FILES,
   `wrangler queues create edaya-production-rs-v2-notifications-dlq` for DLQ,
   then `wrangler queues create edaya-production-rs-v2-notifications` for
   the main queue. Confirm each result, refresh observations and rerun the
   dry run. Never recreate a resource following a timeout without first
   establishing its actual state. Preserve existing staging data and keys.
4. Wrangler binds FILES, BROWSER, EMAIL, producer, consumer, schedule and
   Durable Objects with the qualified Worker upload. Before upload the only
   permitted missing resource is WORKER for fresh production. A repeat on an
   existing Worker must list no creates. Inspect real bindings and versions
   again after the upload, including the main queue's DLQ assignment.
5. Verify [social clients](social-auth.md), signing certificates and return
   URLs with the identity owner. Verify sender authorization, recipient
   restrictions, push projects, provider quotas and callback destinations.
   The unresolved WhatsApp webhook and Spark paths require working destinations
   before switching. Disabled SMS needs no provider. Capture real controlled
   receipt and retry evidence during the approved hosted checks.

## Private inputs

For one-time production initialization set `EDAYA_WORKER_SECRETS` privately
to an object with `environment`, `worker` and a `secrets` map. Use the exact
target and Worker in the table. Supply fresh, separately managed values for
the [validated keys](../tooling/xtask/src/seed.rs). Use dedicated signing,
identity, file and invitation secrets. Keep all previous account key versions
needed for decryption in staging. No SMS credential, raw R2 access key or
database connection is needed. Preserve original secret values privately.
Never put the envelope in an artifact, a command line or the inventory.

Set `PLATFORM_BOOTSTRAP_EMAILS` to **one** privately confirmed operator
address for initial setup. Never add a demo or legacy account. After opening
the API, register that address, verify the email code, accept terms and
complete the required authentication factors. Request an access token for
the canonical API and check `GET /core/platform/me` with the platform actor.
Repeat to confirm the same grants. Remove the bootstrap binding after setup.
An existing operator row, including a revoked row, closes initialization.
Use delegated operator administration for subsequent access changes.
An interrupted setup resumes with the same verified account. Do not clear
the directory or replace keys.

The [deployment job](../.github/workflows/_deployment.yml) requires protected
environment reviewers and secrets limited to the matching release branch.
The deployment step reads `EDAYA_RELEASE_APPROVAL` as
`<environment>:<phase>:<full source commit>`. It also requires
`EDAYA_RELEASE_INVENTORY` with the audited observations, `fixture` false,
`accountHash` equal to the lowercase SHA-256 hex of the Cloudflare account ID
and `manifest` equal to the SHA-256 hex of the exact qualified
`.release/manifest.json` bytes. Refresh this record after any rerun or phase
change. A run attempt is part of the manifest. Keep first-provisioning
secrets unset on all subsequent uploads. An ambiguous initial upload requires
fresh ownership evidence before retry.

### Prior phase evidence

A `paused` upload, including an emergency pause, needs no predecessor.
Before either opening step, have the environment reviewer match the currently
serving Worker version and prior deployment receipt to the new source commit,
confirm the canonical domain points only to this Worker and check that legacy
processing remains silent. Record the version, route observation, UTC time
and probe results in the protected release record. For `api`, complete step 3
below and include this `predecessor` object in `EDAYA_RELEASE_INVENTORY`
using the actual environment, Worker, origin and full commit.

```json
{
  "predecessor": {
    "environment": "staging",
    "worker": "edaya-staging-rs",
    "sourceCommit": "<full source commit>",
    "canonicalOrigin": "https://staging.api.edayaplus.com",
    "phase": "paused",
    "verified": true
  }
}
```

For `active`, repeat the review against the serving API-only deployment,
set the prior phase to `api` and add `"authenticated": true` inside
`predecessor` only after step 4's fresh sign-in, grant and denial checks
pass. Public discovery and a 401 alone are insufficient. The deploy gate
checks this attestation before uploading. The reviewer must establish the
live facts and refresh them after any change. On uncertainty, stay paused.

## Switch and recover

1. Rehearse each package locally with `cargo xtask build staging` then
   `cargo xtask smoke staging`. Repeat for production. The second package
   replaces `.release`, so save the first receipt separately. Both use
   Wrangler dry runs, route-free configurations and loopback smoke tests.
   The default `EDAYA_RELEASE_PHASE` is `paused`. Requalify each subsequent
   phase with the same phase selection throughout build and verification.
2. During approved maintenance freeze all writers and publishing. Close the
   old API, temporary host, private maintenance and direct integrations.
   Stop legacy scheduling, queue consumption and external retries. Check
   pending sign-ins, payments, uploads, leases, alarms, outboxes and dead
   letters. Drain or account for every in-flight effect. Preserve both
   environments. The paused upload makes no claim about the canonical host.
3. Verify the paused Worker version and bindings. With distinct authorization,
   transfer the canonical custom domain once. Keep temporary hosts closed.
   Check that no service binding or alias bypasses maintenance. Confirm CORS
   preflight on trusted origins and rejection on an untrusted origin. Check
   `GET /reference`, `GET /auth/edaya/methods` and `GET /.well-known/jwks.json`
   for 200, the expected service, channels and ES256 keys. Require 503 on
   `GET /core/authorization/profiles`, login and write admission. Confirm
   cron, consumers and alarms remain paused. Treat discovery that initializes
   storage as a possible write.
4. Qualify and separately approve `api` to open admission only. Require 401
   on an unauthenticated profile request, fresh sign-in on the same account,
   correct grants and denied cross-school access. Reconcile pending uploads
   and deliveries. Qualify and approve `active` to resume jobs and scheduling.
   Confirm no legacy processing and monitor one complete staging daily cycle.
5. Before any possible new write or external effect, an approved recovery
   may restore the previous verified route after closing the candidate.
   Following a write, sign-in, delivery attempt or uncertain result, pause
   affected work and recover against the same Rust stores and queues.
   Recheck the payment ledger before retrying the original command with the
   same ID. Confirm provider status for uncertain sends before any resend.
   Preserve the original ticket on DLQ replay into that environment's queue.
   Stop on lost work, duplicates or an unverifiable outcome. Never route
   accepted Rust writes to a divergent database.
