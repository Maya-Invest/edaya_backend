# EDaya infrastructure adoption plan

**Decision proposed** — Create a private `Maya-Invest/edaya_infra` repository. Start with inventory and a single staging import. Keep the current deployment pipelines running independently. The first import should add one Terraform state entry and leave the live setting unchanged.

**Scope** — Adopt existing infrastructure in small batches. Creating resources, changing authentication policy, moving data, switching domains and retiring legacy systems are separate projects. This plan authorizes no remote changes.

## 1. What we have and what we need to verify

The references below identify the source snapshots used for planning. Refresh them before importing. A release branch, a successful workflow and a live provider inventory answer different questions.

| Area | Evidence | Consequence |
|---|---|---|
| GitHub | The former `edaya_backend_rust` and `edaya_mobile` URLs resolve to [edaya_backend](https://github.com/Maya-Invest/edaya_backend) and [edaya_frontend](https://github.com/Maya-Invest/edaya_frontend). Both have staging and production environments. All four `CLOUDFLARE_ACCOUNT_ID` variables matched during review. | Use canonical repository names and verify immutable repository IDs. Keep four independent variables. Do not consolidate or rename them during import. |
| Cloudflare access | The connected account did not match the account in those release environments. | **Hold all Cloudflare imports** until a read-only identity can see the matching account, zone and deployed resources. Missing access never justifies creating a replacement. |
| Rust staging | [Staging configuration](https://github.com/Maya-Invest/edaya_backend/blob/0379fd544f8b620ecdc354eebb36013a672fdb4d/apps/cloudflare/wrangler.staging.jsonc) and [deployment run](https://github.com/Maya-Invest/edaya_backend/actions/runs/49983355798) identify `edaya-staging-rs`, `staging.api-rs.edayaplus.com`, bucket `edaya-staging`, ten Durable Object bindings, a notification queue and dead-letter queue, and a five-minute schedule. | Verify the Worker version, bucket consumers, queue IDs and route ownership in the correct account. Treat the bucket as shared until proven otherwise. |
| Rust production | [Production configuration on main](https://github.com/Maya-Invest/edaya_backend/blob/c30e2e341b0d91c87e243f577409b8ec0bdb73e9/apps/cloudflare/wrangler.production.jsonc) names `edaya-production-rs`, bucket `edaya-production`, three Durable Object bindings and no queue declaration. [Production configuration on dev](https://github.com/Maya-Invest/edaya_backend/blob/e9375bc85ea00eb6e5049af38fc1163f5218609d/apps/cloudflare/wrangler.production.jsonc) names `edaya-production-rs-v2`, bucket `edaya-production-rs-v2`, ten bindings and queues. Both name `api-rs.edayaplus.com`. | **Hold production adoption** until the active version, routes, migrations, bindings and data owners are reconciled. Record both generations if they coexist. Never infer a rename or retarget a binding. |
| Web and mobile | The [frontend staging publisher](https://github.com/Maya-Invest/edaya_frontend/blob/a1f5c80d08700a3c94b6af035c36f8b16c53ebb9/tooling/web/worker.mjs) defines Admin, Staff, Guardian, Teacher and Entry Workers. It deliberately omits public routes. The same file was absent on the inspected production branch. | Map each hostname to its actual target. Keep API selection, web assets, Android signing, Play, TestFlight and App Store publication in frontend CI. |
| Legacy and adjacent services | Historical sources mention TypeScript APIs, D1 scheduler databases, Hyperdrive, PostgreSQL, KV, cron queues, the public website, legacy portals and Spark. | Treat these as discovery leads. Identify active callers, writers, backups and owners. No cleanup or import based on age, naming or absence of a public route. |
| Google and Apple | Guardian uses Firebase project `edayaplus`, Android `ca.mayainvest.edaya.guardian` and iOS `ca.maya-invest.edaya.guardian`. | Treat mobile registrations and signing identities as shared across environments until verified. Do not enable or change Firebase Authentication. |

No Terraform configuration was found in the inspected application checkouts. Check with the infrastructure owner for existing state in other repositories, workspaces and backends. **One remote object may belong to only one state.**

## 2. Ownership after adoption

| Object or setting | Owner | Boundary |
|---|---|---|
| Selected GitHub environment variables | Terraform after import | CI reads the same variable names and values. Repository, environment, reviewer rules and secrets stay with current owners. |
| Standalone Cloudflare queue and bucket metadata | Terraform only after explicit handoff | Wrangler continues to bind existing names. Confirm the deployment path cannot create or reconfigure the same object. Leave it inventory-only if ownership overlaps. |
| Worker scripts, versions, traffic, bindings, queue consumers, retries, schedules, Durable Object migrations and routes declared by Wrangler | Current application release pipelines | No Terraform Worker resource, script upload, migration, cron rewrite or domain attachment during adoption. |
| Independently managed DNS records | DNS owner initially | Consider individual imports later. Exclude records managed by Workers custom domains and records tied to active routing changes. |
| Firebase projects and app registrations | Google project owner initially | Prefer data sources. Consider import only after app IDs, fingerprints, other consumers and exact provider support are verified. Do not import one shared app into both environments. |
| OAuth, Apple and build configuration | Platform administrators and application CI | Register standard Google clients and Apple identifiers through supported provider workflows. Store a reviewed inventory of public IDs. Keep private keys, Apple JWTs, Firebase credentials and release tokens outside Terraform. |
| Data and operational jobs | Existing service owners | No R2 objects, DB rows, schema migrations, queue messages, school data, account exports, seed, reset or key rotation operations. |

The repository can remain useful even if some rows stay inventory-only permanently. Infrastructure adoption must not make an application release depend on a Terraform run.

## 3. Repository and state

```text
edaya_infra/
  README.md
  inventory/             # Ownership register and evidence references
  bootstrap/             # Separate state storage and CI identity setup
  stacks/
    staging/github/
    staging/cloudflare/
    production/github/
    production/cloudflare/
    shared/google/
    shared/cloudflare/   # Only resources proven to serve multiple environments
  modules/               # Extract repeated patterns after the pilot
  policy/                # Plan checks and allowlist tests
  runbooks/              # Import, drift, ownership release and recovery
  .github/workflows/     # Validation, trusted plan, approved import, drift
```

- Give each populated stack its own root, backend key, access policy, CI identity and concurrency group. Keep shared and production access separate from staging. Create roots only when needed.
- Prefer an existing approved remote backend with locking and version history. If none exists, propose dedicated versioned [GCS state storage](https://developer.hashicorp.com/terraform/language/backend/gcs) in an infrastructure project with separate access boundaries, public access blocked and recovery tested. Never reuse an application bucket. Bootstrap is a separate reviewed creation plan. Migrate any initial local state into protected storage and verify it before proceeding.
- Pin Terraform and provider versions, commit each root's lock file and verify upgrades separately. Keep state, saved plans, plan JSON, credentials and local variable files out of Git, PR comments and ordinary build artifacts. [Terraform state can include sensitive data](https://developer.hashicorp.com/terraform/language/state/sensitive-data).
- Use short-lived identities where supported. During import, grant state write and lock access separately from provider access. Use read-only provider credentials wherever possible. If a provider requires broader privileges, record that exception and require a protected, reviewed job before granting them. Never reuse application deployment tokens.
- Require a reviewed PR, protected default branch and a separate protected execution environment in the new repository. Confirm the GitHub plan supports the chosen controls. If approval gates are unavailable, use a reviewed operator-run import with equivalent separation. Existing application workflow permissions stay unchanged.

### Inventory record for each object

Record provider, account or project, environment, stable remote ID, resource type, current owner, every reader and writer, source revision, observed version, existing state address if any, proposed root and address, provider import ID, risk, recovery owner, test evidence and last verification time. Use redacted references for sensitive identifiers.

Use the sequence **discovered → verified → import proposed → imported → observed → managed**. Mark uncertain or externally owned items **held** and write down the reason. Importing records an association. A separate decision permits future changes.

## 4. Rollout and decision gates

| Phase | Work | Exit condition |
|---|---|---|
| 0. Inventory | Platform lead and app owners reconcile GitHub, Cloudflare, Google and Apple records with release manifests and live targets. Record baseline health and recent successful releases. | Pilot identity and owner verified, no competing state or writer. Unresolved entries are held individually. |
| 1. Foundation | Infrastructure owner creates the private repo, state isolation, validation and import policy. Test lock contention, state recovery and rejection of a deliberately unsafe plan using disposable resources. | A second reviewer can reproduce the plan. CI rejects creates, updates, replacements, deletions, unapproved imports and incomplete plans. |
| 2. GitHub pilot | Import only `edaya_backend / staging / CLOUDFLARE_ACCOUNT_ID`. Use the procedure below. | One import, zero provider mutations, empty follow-up plan, unchanged variable and successful next ordinary staging release. |
| 3. Expand staging | Import the frontend staging variable separately. After the account check, consider one standalone staging dead-letter queue, then its primary queue, then an exclusively owned bucket. | Each batch meets the same gates. Compare consumer settings, backlog, storage access and release behavior. Shared or disputed resources stay held. |
| 4. Shared services | Inventory Google apps and OAuth clients. If useful, read Firebase app metadata and rehearse importing one registration without changing SHA hashes. Review shared buckets and DNS separately. | All affected app owners approve. No difference in fingerprints, client IDs, sign-in, push delivery or host mappings. Skip any resource with an unexplained diff. |
| 5. Production | Rebuild the inventory from production. Resolve the Worker and bucket discrepancy and obtain production approval before any import. Start with one GitHub variable, then repeat only successful, justified staging patterns, one resource class per review. | Production discrepancy resolved, staging observation complete, recovery demonstrated, explicit production approval and unchanged service health. |
| 6. Steady state | Schedule read-only drift plans, route findings to owners, and review ordinary configuration changes in separate PRs. | No automatic remediation. Any change to deployments, traffic, resource lifetime or credentials follows its own rollout and rollback plan. |

Proposed observation window before production is at least one normal staging deployment for each affected pipeline and 48 hours of stable health. Extend it for low-frequency jobs. Do not trigger a deployment solely to satisfy this milestone.

## 5. First import runbook

**Target** — The existing staging variable in `Maya-Invest/edaya_backend`. This exercises real import, state locking and review without taking ownership of a running service. It is still release-critical. The value must stay identical.

1. Confirm the repository ID, environment and variable through GitHub. Verify the owner, compare the value privately with the release target and check for other state owners. Record a digest and update timestamp. Stop if the variable is missing or differs from the approved baseline.
2. In `stacks/staging/github`, configure the pinned GitHub provider for owner `Maya-Invest`. Supply the approved existing value through a controlled input. Do not import the environment itself. The following example uses the [provider's import format](https://registry.terraform.io/providers/integrations/github/latest/docs/resources/actions_environment_variable).

```hcl
variable "existing_cloudflare_account_id" {
  type     = string
  nullable = false
}

resource "github_actions_environment_variable" "backend_account" {
  repository    = "edaya_backend"
  environment   = "staging"
  variable_name = "CLOUDFLARE_ACCOUNT_ID"
  value         = var.existing_cloudflare_account_id

  lifecycle {
    prevent_destroy = true
  }
}

import {
  to = github_actions_environment_variable.backend_account
  id = "edaya_backend:staging:CLOUDFLARE_ACCOUNT_ID"
}
```

3. Validate the exact commit in a trusted job. Capture the current state version, lineage and serial. If this is the first state, record that it was empty. Coordinate only edits to this variable while the import runs. Existing releases can continue reading it.

```sh
terraform init -input=false -lockfile=readonly
terraform fmt -check
terraform validate
terraform plan -input=false -lock-timeout=5m -out=pilot.tfplan
terraform show -json pilot.tfplan > pilot.private.json
```

4. Evaluate the [plan JSON](https://developer.hashicorp.com/terraform/internals/json-format) privately. Require exactly one matching import address and ID, with managed actions limited to `["no-op"]`. Permit only approved read-only data lookups. Reject extra imports, creates, updates, replacements, deletes, moves, forgets, deferred actions, unexpected drift, unknown identity or value, and unsupported plan formats. Confirm **1 to import, 0 to add, 0 to change, 0 to destroy**. A successful plan command alone is insufficient.
5. Require a reviewer to approve the commit, target, plan digest and summary. Recheck the remote value and state version immediately before applying. Discard the saved plan if the baseline, credentials, commit or state changed. Never run a fresh unreviewed plan in the apply step.

```sh
terraform apply -input=false -lock-timeout=5m pilot.tfplan
terraform plan -input=false -lock-timeout=5m -detailed-exitcode
```

6. Require exit code 0 for the second plan. Code 1 means an error and 2 means differences remain. Compare the live value digest and timestamp, confirm the state address and record the state version. Dispose of private plan files on the ephemeral runner. Keep only sanitized evidence.
7. Observe the next ordinary staging release and record its qualified revision, destination and health checks before expanding ownership.

Use [declarative imports](https://developer.hashicorp.com/terraform/language/import) for subsequent batches. Confirm import formats against each pinned provider. For example, [Cloudflare queues](https://registry.terraform.io/providers/cloudflare/cloudflare/latest/docs/resources/queue) use account and queue IDs, while [R2 buckets](https://registry.terraform.io/providers/cloudflare/cloudflare/latest/docs/resources/r2_bucket) also require the correct jurisdiction. Never guess these from a hostname.

## 6. Safety checks and rollback

Capture comparable before-and-after observations for every batch. If a legitimate application deployment changes a baseline, reconcile its release receipt and regenerate the plan. Do not freeze unrelated deployments.

| Check | Evidence required |
|---|---|
| GitHub | Same repository, environment, variable digest, permissions, triggers and release destination. No application release triggered by an import. |
| Edge and routing | Same host mapping, TLS, API response status, allowed and denied origin behavior, active Worker versions and traffic allocation, except for separately authorized releases. |
| State and messaging | Same bucket identity, jurisdiction, retention, access and bindings. Same queue IDs, consumer, retry policy, schedules and Durable Object classes. Investigate unexpected errors, backlog or dead letters. |
| Authentication | Existing phone and email paths, MFA and invitation behavior remain available. Use synthetic staging accounts for authorized tests. No production messages, account creation or credential changes as part of import. |

**Stop before apply** if ownership is disputed, the target provider account differs from the approved baseline, the provider cannot read the resource, or the plan changes anything remotely. Correct the configuration or defer the object. Do not silence discrepancies with broad `ignore_changes`. [Terraform lifecycle safeguards](https://developer.hashicorp.com/terraform/language/meta-arguments/lifecycle) supplement the plan policy.

**If an import partially succeeds**, pause that state’s automation. Compare provider reality and state addresses with the recorded baseline. Preserve successful associations and replan only the unresolved items. Never retry a stale saved plan.

**To release an association**, remove its import and resource blocks together and propose a [removed block](https://developer.hashicorp.com/terraform/language/block/removed) with `destroy = false`. Use a separate approved recovery policy permitting only the specified forget action. Verify the object still exists, its values match and the new plan is empty. Reverting Git alone could schedule a deletion.

**If state is damaged**, stop writers, preserve the current version and reconcile lineage and serial before an approved restore. If a live setting changed, its current service owner restores the exact previous value using the provider’s recovery process. Restoring Terraform state cannot undo a remote change. Resume after service checks and a clean plan.

## 7. Guardian authentication stays independent

Keep the [Guardian setup](social-auth.md) on its own schedule. Standard [Google Sign-In clients](https://developers.google.com/workspace/guides/create-credentials) remain console-managed. Record public client IDs by platform and certificate, the web origin, iOS scheme and verification owner. The [Firebase Android app resource](https://registry.terraform.io/providers/hashicorp/google/latest/docs/resources/firebase_android_app) can manage fingerprints, so an import must preserve the complete existing set. Leave it read-only if another tool manages them.

Keep social provider flags, `EDAYA_SOCIAL_CLIENTS`, `EDAYA_ORIGINS` and `TRUSTED_ORIGINS` with the Rust release manifest. Keep the reversed Google client ID in the iOS build configuration. Adding the Guardian web origin, enabling sign-in, changing Apple notification routing and deploying the pending auth code all require separate application changes. None is a prerequisite for the GitHub pilot.
