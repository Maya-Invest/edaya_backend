# EDaya Rust staging

This release targets `edaya-staging-rs` at `https://staging.api-rs.edayaplus.com`. The existing API remains at `https://staging.api.edayaplus.com`. The [Wrangler file](../apps/cloudflare/wrangler.staging.jsonc) declares a separate custom domain, ten SQLite-backed Durable Object classes, the existing private R2 bucket `edaya-staging`, Cloudflare Email and Browser Run.

The `v2` migration creates ten fresh namespaces. Existing accounts, sessions, schools and outstanding jobs stay in the old stores. The original `School`, `Platform` and `Identity` classes have no active bindings. Their retained exports reject requests and ignore alarms. Users must register again or use newly seeded accounts. Deployment does not seed or reset data.

CI keeps the existing Worker secrets and adds a missing signing key as described in the [release guide](ci.md#configure-github). The local provisioning commands below require a complete private file. An older file with twelve keys is insufficient for full provisioning.

## Run locally

Use the Rust, Wasm and Bun tools in [the README](../README.md). The release and smoke test run independently of the other EDaya repositories. Install pinned development packages in `tooling/cloudflare` once with `bun install --frozen-lockfile --ignore-scripts`.

| Command | Local effect |
| --- | --- |
| `cargo xtask build staging` | Compile the Worker, package the upload under `.release/` and check its bytes with Wrangler |
| `cargo xtask staging dry-run` | Package the staging Worker with Wrangler and run sign-in, seeding, verification and reset tests on loopback |
| `cargo xtask staging accounts` | Round-trip synthetic accounts with a throwaway key |
| `cargo xtask staging prepare` | Validate the original staging settings and create the ignored provisioning file once |
| `cargo xtask staging check` | Check the private inputs and release configuration without printing values |
| `cargo xtask staging verify` | Run the private checks, contract and dependency checks, formatting, native tests, synthetic copy and packaged smoke test |

The packaged module is `.release/modules/index.js` plus the Wasm file it imports. Wrangler can leave earlier content-addressed files in the output directory. The test loads only the referenced module. It uses local R2, synthetic identity keys, fixture legal pages and intercepted WhatsApp requests. No production client settings or remote services change during verification.

## Configuration and privacy

The Worker has no dependency on another API Worker, PostgreSQL or D1. Rust handles public requests and data operations. [The staging entrypoint](../apps/cloudflare/staging/index.js) also forwards private demo commands to the Platform object. The `staging-seed` feature includes only the synthetic history loader and the private seed handlers. The `local-fixtures` feature enables test providers and OTP capture. Keep it disabled for release.

- The staging API origin, issuer and audience are the new domain. Browser origins, the current Staff web address and provider template URLs are retained. Existing web and mobile builds continue to target the current API until their environment points to the Rust address. Test invitation links with a frontend configured for the Rust API.
- [Account, Identifier and the eight other classes](durable-objects/implementation.md) start in fresh SQLite namespaces. The verified bootstrap email list is copied privately. A disabled operator is never re-enabled by bootstrap.
- The R2 adapter restricts physical keys to `rust/v2/uploads/`, `rust/v2/schools/`, `rust/v2/imports/` and `rust/v2/documents/`. The importer has a separate read path under `rust/v2/migration/`. This is application-level separation inside the staging bucket. The R2 binding itself has bucket-wide access.
- The five-minute schedule handles identity maintenance, queued invitations and ownership recovery. The Worker keeps its staging queues. Delivery requires an active ticket in a new outbox.
- Email uses the native binding. Phone verification uses WhatsApp. SMS stays disabled. Push uses the staging Firebase service account. PDF generation uses [Browser Run Quick Actions](https://developers.cloudflare.com/changelog/post/2026-05-28-use-browser-run-quick-actions-directly-from-workers/).

The private provisioning input is `.local/staging/secrets.json`, mode 0600. Keep it out of Git, Worker bundles, logs and shared artifacts. It contains the eight approved staging credentials, the confirmed staging FCM service account, the operator email list and independent file, invitation and ES256 signing secrets. Preserve these generated secrets across releases to keep outstanding links valid. The deployment token and the two unrelated integration secrets are excluded.

For one-time preparation, supply `EDAYA_STAGING_CONFIG` and `EDAYA_STAGING_SECRETS` or put `config.staging.jsonc` and `secrets.staging.json` under `.local/staging/inputs/`. Supply the FCM service account via `EDAYA_FCM_FILE` or the `FCM_SERVICE_ACCOUNT_JSON` field in the secrets input or that directory's `.env`. After preparation the check reads the private file locally. Re-running preparation checks for drift and preserves existing signing keys. Only the deployment process needs this file. The project’s pinned Wrangler accepts it via `--secrets-file`.

## Staging demo schools

These commands affect the live Rust staging Worker. For an offline exercise, run `cargo xtask staging dry-run`. The regular production build omits both the seed feature and the named entrypoint. There is no public seed route.

1. Publish this revision using `apps/cloudflare/wrangler.staging.jsonc`. If planning an initial identity copy, complete it **before** registering any demo users. The importer requires an empty account store.
2. Choose three distinct test accounts with mailboxes you control. Complete normal email registration for each on **Staging (Rust)**. These can also be existing active accounts. Seeding grants the staff account ownership of both demo schools. The other two accounts receive a teacher profile and a guardian profile at Cocody.
3. Save the mapping in the ignored file `.local/staging/demo.json`. Replace all three examples with the actual registered addresses. Keep the file private.

```json
{
  "staff": "owner@example.test",
  "teacher": "teacher@example.test",
  "guardian": "guardian@example.test"
}
```

4. Use Node 22 with Wrangler authenticated to the staging Cloudflare account. Run the following commands from the Rust repository.

```sh
cargo xtask seed staging
cargo xtask seed staging verify
```

5. Select **Staging (Rust)** in each client and sign in again with the corresponding address. The apps use normal verification and MFA. The local demo addresses and test mailbox are never used for staging.

The CLI uses [Wrangler's platform proxy](https://developers.cloudflare.com/workers/wrangler/api/) and a [named service binding](https://developers.cloudflare.com/workers/runtime-apis/bindings/service-bindings/rpc/#named-entrypoints) to `edaya-staging-rs`. The CLI needs permission to use remote bindings. It accepts no alternative URL. A staging-only check pins the origin, issuer, audience, bucket name and SHA-256 of the contact-free dataset. The seed command reuses the standalone demo data in this repository. No TypeScript backend checkout or database is involved.

Seeding creates the two missing demo schools, publishes memberships and restores any missing sample portraits. Repeating it preserves school edits. Verification checks the three active accounts, tenant owners, memberships, profiles, minimum row counts and 30 portrait objects. It never repairs missing data.

### Reset and recovery

The following command discards edits to the **two marked demo schools** and reloads their sample records. It can also change the three linked accounts after editing the mapping. Run it while the demo is idle.

```sh
cargo xtask seed staging reset --confirm edaya-staging-rs
cargo xtask seed staging verify
```

Reset preserves registered accounts, other schools, operator settings and platform audit records. It only writes the known sample portrait keys. It does not purge other uploaded objects from the shared bucket. Each school commits independently. The platform publishes memberships last. If interrupted, repeat the same operation with the same mapping and verify again.

| Failure | What to do |
| --- | --- |
| `demo_account_missing` or `demo_duplicate_account` | Verify all three addresses belong to distinct active accounts on Rust staging. |
| `demo_not_seeded` | Run the initial seed command. |
| `demo_recipe_changed` | Run the CLI at the deployed revision. For an intentional dataset change, review `testing/backend/fixtures/staging.json` and update its digest in `apps/cloudflare/src/runtime/demo.rs`. |
| `demo_mapping_changed` | Restore the original mapping or explicitly reset the demo to apply a new mapping. |
| `demo_portrait_missing` | Run the seed command again to restore sample portraits. |
| `demo_unmanaged_school` or `demo_school_in_use` | Stop and inspect the conflicting tenant, reservation, transfer, integration or support grant. Never mark a real school as a demo. |

## One-time identity copy

The following procedure is for a future cutover. The local check uses synthetic accounts only. A real export reads personal data. Use a read-only staging database connection with an explicitly verified target. Before accepting sign-ins on the new Worker, finish the initial copy so existing account IDs take precedence.

Run `cargo xtask staging accounts` for a synthetic snapshot round trip.

The [read-only SQL](../tooling/staging-accounts/export-accounts.sql) captures accounts, active identifiers, verification and recovery flags, provider links, language settings, terms records and encrypted MFA data in a repeatable-read transaction. It excludes expired and active sessions, OTPs, authentication challenges, teacher codes, device tokens, signing keys, school data and memberships. Disabled and pending accounts retain their status. Account changes after the snapshot do not synchronize. Existing users must sign in again. MFA seeds and recovery hashes are copied, so a recovery code consumed on one version can remain valid on the other until rotated.

For a later authorized export, use a staging-only libpq service profile. The command below requires an unused output directory. The final row count is mandatory. A partial stream fails validation.

```sh
set -o pipefail
umask 077
export EDAYA_STAGING_SECRETS="$PWD/.local/staging/secrets.json"
PGSERVICE=edaya_staging_readonly psql -XqAt -v ON_ERROR_STOP=1 -f tooling/staging-accounts/export-accounts.sql |
  cargo run --quiet --locked -p edaya-staging-accounts -- --seal .local/staging/initial-copy
```

The Rust tool verifies identifiers and key versions, decrypts existing MFA envelopes for validation, seals batches of up to 100 accounts and checks the encrypted round trip. It prints the count and root SHA-256. Each batch is limited to 4 MiB and identifies the next batch by digest. Keep the terminal output with the release record. The export process holds the input in memory on the operator machine.

1. During an authorized release, place only the sealed files under `edaya-staging/rust/v2/migration/` using their exact filenames. Provision the private inputs and set `EDAYA_ACCOUNT_IMPORT` to the printed root digest on the Rust Worker before serving traffic. The checked-in configuration has no import pin.
2. The scheduled event reads one encrypted batch per run. It verifies the pin, authenticated encryption and target before committing rows and the next digest together. Sign-in is unavailable during the copy. An interrupted batch is retried from its last committed digest. Changing or removing the pin mid-copy blocks progress. An unrelated nonempty store is rejected. No public import route exists.
3. After the final batch, repeat runs with the same pin are harmless. Confirm fresh sign-in, MFA, expected IDs, the operator list and an empty school list. Remove the pin and the temporary sealed objects after verification. Keep the current API online while validating the new one.

## Verification limits

The local staging run does not verify DNS or TLS, actual provider delivery, live legal pages, the Cloudflare PDF engine or hosted performance. The Rust print layout and notification previews need staging review. The Rust terms version covers the extracted bilingual sections. A client with an old version must fetch the Rust terms before accepting. No live account export, bucket upload, custom domain registration or deployment is part of the local commands.
