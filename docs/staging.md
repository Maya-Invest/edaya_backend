# EDaya Rust staging

The [staging configuration](../apps/cloudflare/wrangler.staging.jsonc) targets
`edaya-staging-api` at `https://staging.api.edayaplus.com`. The initial package
pauses API, scheduler and jobs. [Provisioning and recovery](cutover.md)
covers the separate approved domain transfer and reopening steps.

Keep the shared bucket `edaya-staging`, both queues and the existing v2
namespaces. The original unbound `School`, `Platform` and `Identity` classes
continue to reject requests and ignore alarms. Users sign in again on their
existing accounts. Preserve signing and encryption keys. Missing credentials
block deployment.

## Run locally

Use the Rust, Wasm and Bun tools in [the README](../README.md). The release and smoke test run independently of the other EDaya repositories. Install pinned development packages in `tooling/cloudflare` once with `bun install --frozen-lockfile --ignore-scripts`.

| Command | Local effect |
| --- | --- |
| `cargo xtask build staging` | Compile the Worker, package the upload under `.release/` and check its bytes with Wrangler |
| `cargo xtask staging dry-run` | Package the staging Worker with Wrangler and run sign-in, seeding, verification and reset tests on loopback |
| `cargo xtask staging prepare` | Validate a private staging credential envelope and create the ignored provisioning file once |
| `cargo xtask staging check` | Check the private inputs and release configuration without printing values |
| `cargo xtask staging verify` | Run the private checks, contract and dependency checks, formatting, native tests and packaged smoke test |

The packaged module is `.release/modules/index.js` plus the Wasm file it imports. Wrangler can leave earlier content-addressed files in the output directory. The test loads only the referenced module. It uses local R2, synthetic identity keys, fixture legal pages and intercepted WhatsApp requests. No production client settings or remote services change during verification.

## Configuration and privacy

The Worker has no dependency on another API Worker, PostgreSQL or D1. Rust handles public requests and data operations. [The staging entrypoint](../apps/cloudflare/staging/index.js) also forwards private demo commands to the Platform object. The `staging-seed` feature includes only the synthetic history loader and the private seed handlers. The `local-fixtures` feature enables test providers and OTP capture. Keep it disabled for release.

- The public origin, issuer and audience use canonical staging. Staff and Admin web clients use separate origins and cookies. Invitation links land on `staging.app.edayaplus.com`.
- Existing operators and revocations survive repeated setup. No demo accounts or schools are created by deployment.
- The R2 adapter restricts physical keys to `rust/v2/uploads/`, `rust/v2/schools/`, `rust/v2/imports/` and `rust/v2/documents/`. This is application-level separation inside the staging bucket. The R2 binding itself has bucket-wide access.
- The five-minute schedule resumes ownership transfers even with mail disabled. When mail is enabled it also signals pending Platform invitations. Delivery requires an active ticket in the durable outbox. [Account alarms](durable-objects/implementation.md#identity-projection-recovery) retry Identity projections.
- Email uses the native binding. Phone verification uses WhatsApp. SMS stays disabled. Push uses the staging Firebase service account. PDF generation uses [Browser Run Quick Actions](https://developers.cloudflare.com/changelog/post/2026-05-28-use-browser-run-quick-actions-directly-from-workers/).

For a private offline credential check, supply `EDAYA_STAGING_SECRETS` or
`.local/staging/inputs/secrets.staging.json` in the [credential envelope](cutover.md#private-inputs)
format. Preparation writes an ignored mode 0600 file at `.local/staging/secrets.json`
once. Repeating it rejects drift. This command never creates replacement keys.
Existing deployments reuse their bound secrets. Never upload the local file
over an existing Worker.

## Staging demo schools

These commands affect the live Rust staging Worker. For an offline exercise, run `cargo xtask staging dry-run`. The regular production build omits both the seed feature and the named entrypoint. There is no public seed route.

1. After a separately approved staging rollout, verify the API is open. The private binding rejects seed and reset during the API pause.
2. Choose three distinct test accounts with mailboxes you control. Complete normal email registration for each on **Staging**. These can also be existing active accounts. Seeding grants the staff account ownership of both demo schools. The other two accounts receive a teacher profile and a guardian profile at Cocody.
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

5. Select **Staging** in each client and sign in again with the corresponding address. The apps use normal verification and MFA. The local demo addresses and test mailbox are never used for staging.

The CLI uses [Wrangler's platform proxy](https://developers.cloudflare.com/workers/wrangler/api/) and a [named service binding](https://developers.cloudflare.com/workers/runtime-apis/bindings/service-bindings/rpc/#named-entrypoints) to `edaya-staging-api`. The CLI needs permission to use remote bindings. It accepts no alternative URL. A staging-only check pins the origin, issuer, audience, bucket name and SHA-256 of the contact-free dataset. The seed command reuses the standalone demo data in this repository. No TypeScript backend checkout or database is involved.

Seeding creates the two missing demo schools, publishes memberships and restores any missing sample portraits. Repeating it preserves school edits. Verification checks the three active accounts, tenant owners, memberships, profiles, minimum row counts and 30 portrait objects. It never repairs missing data.

### Reset and recovery

The following command discards edits to the **two marked demo schools** and reloads their sample records. It can also change the three linked accounts after editing the mapping. Run it while the demo is idle.

```sh
cargo xtask seed staging reset --confirm edaya-staging-api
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

## Account continuity

Preserve Rust staging accounts, school data and files in place. Require a fresh sign-in after the issuer changes. Never import legacy accounts, sessions, files or queued work. Production uses separate empty stores and its own private bootstrap.

## Verification limits

The local staging run does not verify DNS or TLS, actual provider delivery, live legal pages, the Cloudflare PDF engine or hosted performance. The Rust print layout and notification previews need staging review. The Rust terms version covers the extracted bilingual sections. A client with an old version must fetch the Rust terms before accepting. No live account export, bucket upload, custom domain registration or deployment is part of the local commands.
