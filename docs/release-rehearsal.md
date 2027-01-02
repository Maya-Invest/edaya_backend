# Canonical API maintenance windows

Use this schedule separately in each environment. Times are planning offsets,
never automatic triggers. Hold the current step if its evidence is incomplete.
The incident lead and any release owner may stop the run. The service owner
must approve each live switch, publication and recovery before it occurs.

Review the private dependency inventory, [provisioning plan](cutover.md),
[client transition](mobile-upgrades.md) and [CI triggers](ci.md). Record SHA,
tree, package hash, workflow run and attempt, domain owner, approved stage,
operator and UTC timestamp for every action. Use synthetic or redacted evidence.

## Local rehearsal

After `cargo build --locked -p xtask`, run the following from the backend root.
The script compares the actual paused, API-only and active plans for the named
environment and checks a proposed event sequence. It neither queries live
resources nor proves the operators performed these events.

```sh
node --test tooling/cloudflare/rehearsal.test.mjs
for target in staging production; do
  node tooling/cloudflare/rehearsal.mjs "$target" close drain pause transfer probe api sign-in active
  node tooling/cloudflare/rehearsal.mjs "$target" close drain pause transfer no-effects-verified restore-approved
  node tooling/cloudflare/rehearsal.mjs "$target" close drain pause transfer uncertain pause reconcile
  node tooling/cloudflare/rehearsal.mjs "$target" close drain pause transfer probe api sign-in pause reconcile
done
```

Run both packaged smoke suites separately. The fixture suite interrupts and
replays a payment and a delivery using real local stores. A synthetic receipt
cannot prove provider receipt or authorize a route transfer.

## Prerequisites for each window

- **Staging.** Retain `edaya-staging-api`, signing and encryption keys, Rust
  namespaces, queues and shared files. Record account, school, enrollment
  and file checks for after sign-in. Verify the owner of each alternative
  route. Keep Spark offline pending separate qualification. Verify no
  remaining callers, reconcile outstanding legacy receipts and confirm
  [WhatsApp callback ownership](cutover.md#whatsapp-callback) before scheduling.
- **Production.** Require a separately approved candidate after a complete
  successful staging day. Confirm no business records, files, pending work
  or external obligations require preservation. Stop if that changed. Confirm
  separate `edaya-production-rs-v2` stores, credentials, private bootstrap,
  recipient controls and no test or reset access. Never copy staging state.
- **Web and mobile.** Keep Svelte on `staging.app`, `staging.admin`, `app`
  and `admin` under edayaplus.com. Serve Flutter Staff at `staging.app-dart`
  and Flutter Admin at `staging.admin-dart`. Production uses `app-dart` and
  `admin-dart`. Keep `staging.staff` working until the Svelte sites retire.
  Staging also serves Guardian at `staging.guardian` and Teacher at
  `staging.teacher`.
  Confirm each publisher, DNS record, certificate, redirect, allowed origin
  and cookie boundary before any asset release. Resolve competing Admin scripts first. On staging
  require empty social discovery, fresh email and WhatsApp OTP sign-in
  and rejected SMS. Verify provider registrations separately before enabling
  any social sign-in in production. Test both
  association files on the actual app landing host with the installed
  identifiers, team and release fingerprints. Check old and fresh invitation
  paths and fragments. Never log tokens or forward credentials across origins.
- **Release owner.** Pin the backend first and regenerate both clients. Match
  both schema digests and the exact backend commit. Review feature → dev →
  staging → main and all dispatch, retry and store effects before updating a
  branch. Requalify changed commits and builds, including merge commits.
  No asset, store upload, review request or live test follows from this plan.

## Execution and stop conditions

| Offset | Owner | Evidence required to continue |
| --- | --- | --- |
| T−60 min | Release lead | Exact versions, approvals, rollback access, approved recipients, contact roster and previous verified route recorded. Freeze other releases, cron edits and maintenance. |
| T−30 | Operations | Prepare paused artifacts offline. Inspect queue bindings and scope before attaching consumers. Confirm private bootstrap is ready. |
| T−15 | Traffic and data owners | Close both old and temporary API ingress, including internal writers, callback retries, direct bindings, in-flight requests and signed upload paths. Keep browsers on maintenance. |
| T−10 | Jobs owner | Quiesce legacy schedules, consumers, outboxes, alarms and integrations. Count unacknowledged jobs, DLQ entries, uploads, payments and messages. Resolve outstanding effects or stop. Verify both APIs paused. |
| T−5 | Release owner | Upload the approved paused package without claiming a host. Verify deployment receipt, storage, aliases and consumer pause before transfer. |
| T+0 | Domain owner | Transfer the canonical hostname once, to the verified paused version. Check TLS, route ownership, aliases and paused flags before probing. No two writers may coexist. |
| T+5 | Identity owner | Mark the first possible write **before** discovery. Confirm allowed and rejected origins, discovery and signing keys, correct issuer and audience, 503 for login and writes. Verify legacy silence. |
| T+10 | API owner | Approve the API-only phase, validate its package and open. Check fresh sign-in, stale session denial, operator permissions, same tenant data in staging, cross-school denial, uploads and document retrieval. |
| T+20 | Jobs and client owners | After functional sign-off approve active processing. Verify one schedule and one consumer per intended queue. Confirm controlled receipt, retry behavior, no duplicate effects, and all six client journeys. |
| T+30 onward | Incident lead | Record decision and UTC times. Keep observing until all checks pass. Include at least a full daily cycle in staging with no critical failure. Repeat any affected qualification after a fix. |

Confirm both legacy sides stay disabled once their respective windows succeed.

Stop for any failed critical flow, unauthorized access, loss, unexpected writes,
duplicate effects, unrecoverable jobs, unconfirmed provider or resource setup,
or failed checks. Before any possible write or send, require proof of silence
and approval to close the candidate and restore the previous route. Recheck
single ownership before opening it. After a possible effect, including an
uncertain response, pause and reconcile on the same Rust stores as described
in [recovery](cutover.md). Retain queues, credentials and records. Reopening
requires another decision. Never route accepted Rust writes back to legacy.

Record production acceptance in UTC after verification. Keep the legacy
resources disabled for seven full days from that point. Confirm dependencies
and obtain separate approval for an exact deletion list. Protect Spark, shared
storage, the source archive, the public sites and every unverified asset.
