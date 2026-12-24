# Guardian and Teacher upgrades

Both environments start with no minimum. Each audience needs its own release
record. A listing URL, successful upload or approval for one audience does
not prove installation is possible for the others.

## Discovery contract

Native clients use the public `GET /auth/edaya/methods` before sign-in, with
these additional headers. The response is never cached. Its normal status,
JSON body, authorization and grants do not depend on reported metadata.

| Header | Accepted value |
| --- | --- |
| X-Edaya-Client | `native` |
| X-Edaya-App | `guardian` or `teacher` |
| X-Edaya-Platform | `ios` or `android` |
| X-Edaya-Build | Decimal integer from 1 to 2147483647 without sign or leading zero |

Android reports installed versionCode, including any Play base. For iOS use
the release allocation encoded in CFBundleVersion. Decode `a.b.c` as
`(a - 1) * 10000 + b * 100 + c`. For example, `2.3.4` reports `10304`.
A single decimal build is used as-is. Compare builds only within one app
and platform. Never use a marketing version as a build.

On successful discovery, a build below an enabled minimum receives
`X-Edaya-Upgrade-Minimum` with that decimal minimum, provided a verified
replacement reaches it. Otherwise the header is absent. Missing or invalid
reports, browser clients and integrations continue normally. Clients choose
their own store destinations. An upgrade prompt cannot revoke API access.

## Controlled activation and suspension

Keep the optional per-Worker secret `EDAYA_MOBILE_UPGRADES` absent by
default. The following is a **synthetic disabled example**.

```json
{"guardian":{"android":{"enabled":false,"minimum":42,"verifiedAvailableBuild":43}}}
```

1. For each app and platform, record target environment, current supported
   builds, candidate commit, store ID, signing identity, available build,
   track, territories, rollout percentage, eligible devices and reviewer.
   Verify the exact app from the store on a device in every affected audience.
   Include TestFlight or internal tracks where applicable. Confirm the link
   opens the correct listing, install from it, sign in and reopen an invitation.
2. Require a separate owner decision for each minimum. Hold if any affected
   user cannot obtain a compatible replacement, including a phased rollout.
   In the approved environment, preserve the other combinations and set only
   the reviewed rule to enabled. Use the actual obtainable build as
   `verifiedAvailableBuild`. Keep it at or above the chosen minimum.
   Review any resulting deployment with the same release safeguards.
3. Confirm the header with a below-minimum probe, check its absence at and
   above the minimum and retry after updating. Check a second app and a
   versionless request. Set just the affected rule to disabled if availability
   changes. Recheck both the affected and unaffected audiences. A missing or
   malformed rule cannot mandate an upgrade.

## Clients that cannot display the prompt

Keep the temporary host protected by the same maintenance controls while
assessing installed clients. Never forward credentials to a different store.
Use supported school communications and the public website to direct older
users to the verified store listing. Offer assisted updates and fresh sign-in.
Reissue invalid invitations after verifying the recipient. Do not expose
tokens in links to support or analytics. An unreporting binary cannot be
forced to display this screen or recover a retired hostname on its own.

Before withdrawing access, record usage by hostname and supported version,
verify a working update from an older installed build and a saved temporary
target, and exercise both old and new links on each platform. Keep a hold
on retirement for unresolved supported users. Record explicit disposition
of unreporting clients and the support contact in the release record.

## Local checks

Run `cargo xtask build fixtures` then
`node tooling/cloudflare/mobile-upgrade-test.mjs`. The test uses synthetic
values and intercepts external requests. Add `--serve` to expose the isolated
Guardian Android example on loopback to the Flutter integration test.
Only this example requires a minimum of 42. Stop it after testing.
