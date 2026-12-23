# Guardian sign-in

[Social API](../contracts/social.openapi.yaml) supplements the frozen cutover contract.
The Worker dispatches these routes directly under `/auth/edaya/social`. No new
Durable Object namespace is needed. Missing configuration returns an empty
provider list. Existing OTP login stays available.

## Staging cutover

Keep Google and Apple off. The staging inventory must mark both conditional
secrets disabled and the Worker must have neither binding. After admission
opens, check that `GET /auth/edaya/social/providers?application=guardian`
returns an empty provider list. Use controlled accounts for fresh email and
WhatsApp OTP sign-in and verify SMS remains unavailable. Qualify any future
change separately before changing the staging release check.

## Per-environment configuration

Set the Worker **secret** `EDAYA_SOCIAL_CLIENTS` to a JSON **string** with this shape.
Use separate staging and production clients. Enable one provider at a time after
testing the registered credentials. An application key controls discovery and
client configuration. Existing permissions and MFA govern access.

```json
{
  "guardian": {
    "origin": "https://guardian.example.org",
    "androidPackage": "ca.mayainvest.edaya.guardian",
    "google": {
      "enabled": false,
      "clientId": "WEB_CLIENT_ID",
      "iosClientId": "IOS_OAUTH_CLIENT_ID",
      "presenters": ["ANDROID_OAUTH_CLIENT_ID", "IOS_OAUTH_CLIENT_ID"]
    },
    "apple": {
      "enabled": false,
      "clientId": "APPLE_SERVICES_ID",
      "iosClientId": "ca.maya-invest.edaya.guardian"
    }
  }
}
```

- Include the exact Guardian origin in EDAYA_ORIGINS. Use same-site HTTPS for
  browser sessions. Register the origin with Google and the Android app's
  debug and Play signing certificates. Set EDAYA_GOOGLE_REVERSED_CLIENT_ID
  in the Guardian Xcode build configuration to the reversed iOS client ID.
- Enable Sign in with Apple for the app and associate the Services ID. Register
  `{EDAYA_PUBLIC_ORIGIN}/auth/edaya/social/callback/apple` as the return URL.
  Configure Apple notifications at
  `{EDAYA_PUBLIC_ORIGIN}/auth/edaya/social/apple/events?application=guardian`.
- Supply EDAYA_APPLE_CLIENT_SECRETS as a Worker **secret** containing a JSON
  map from each Services ID and iOS bundle ID to its current developer-signed
  client secret JWT generated with the developer team key. Rotate before
  expiry. Keep the private signing key out of the application.
- Preserve ACCOUNT_SECURITY_KEYS versions needed to decrypt stored refresh
  credentials. Apple unlink revokes the refresh token first. If Apple is
  unavailable the operation fails and can be retried.

## Before a cutover upload

Inspect each existing Worker's bindings and provider discovery with the
identity owner. If `EDAYA_SOCIAL_CLIENTS` is a plain variable, preserve its
exact reviewed JSON privately and migrate it to a secret of the same name
under separate change approval **before the first paused upload**. Confirm
the secret listing and compare discovery, app IDs, origins and callback
registrations with the prior configuration. Stop on any discrepancy. A
release replaces plain variables. Never use `--keep-vars` to retain old
issuer, origin or admission settings.

In the [release inventory](cutover.md#reconcile-a-real-inventory) set
`credentials.EDAYA_SOCIAL_CLIENTS` to the environment name when required.
Set `credentials.EDAYA_APPLE_CLIENT_SECRETS` likewise when using Apple.
Record `"disabled"` for each deliberately absent binding only after checking
that no enabled provider needs it. Preserve credentials needed for unlink
or revocation. Existing uploads compare both choices with Wrangler's secret
list. For fresh production include each required JSON string inside the
private `EDAYA_WORKER_SECRETS.secrets` map. Keep values out of inventories,
public Worker configuration, logs and artifacts. Verify provider discovery
and sign-in again during the API-only phase.

## Flow

Use start, then verify with a Google ID token or Apple authorization code and
the issued nonce. Android returns a sealed code through an explicit package
intent. Browser clients retain the origin-specific HttpOnly cookie. Keep the
transaction handle in protected storage. It expires after 15 minutes.

A linked identity enters login directly. Otherwise contact/start and
contact/verify verify OTP ownership without creating an account. Use login
for account_verified or registration/complete for registration_required.
Only new social registrations require an eligible guardian invitation.
Reuse existing terms acceptance and MFA challenges. Resume with the new
session, select a pending invitation via school if required, then confirm
link with confirm=true. Cancel discards the pending operation. Profile
linking starts with link=true and a recent session.

Existing provider_link snapshots contain provider names and subjects but
lack issuer and client verification evidence. Leave them inert. New
external_v1 records use a digest of canonical issuer and subject and a
separate account/provider slot, coordinated through the existing identity
transaction planner. Social methods never become school contacts or recovery
identifiers. Unlink and verified Apple revocation invalidate account sessions.

## Release checks

Exercise each provider on Android, iOS and web with new and existing accounts,
MFA, cancellation, expired codes, Apple relay addresses, multiple schools,
and unlink/relink. Check that invitation conflicts grant no school access.
Monitor error codes without recording tokens or contact values. Roll back by
disabling the provider in the environment configuration, preserving links.

## Guardian staging build

Use the staging Guardian client in `edaya_frontend/apps/guardian`. Verify
canonical API discovery, invitation landing and a fresh session. Register
`https://staging.api.edayaplus.com/auth/edaya/social/callback/apple`
for Apple and use the Guardian web origin for Google and Worker browser
discovery. Use a signed device build with the Apple entitlement and Google
URL scheme for the final native check. Keep each provider disabled until
its client IDs and secrets are installed.

## Local regression checks

From the Rust root, use the fixture build for the isolated HTTP test.

```sh
cargo xtask build fixtures
node tooling/cloudflare/social-test.mjs
cargo test --locked -p edaya-tests --features local-fixtures --test standalone_identity --test identity_partitions
```

Miniflare runs the Rust authentication endpoints and real identity stores.
The harness intercepts JWKS, token exchange, revocation, OTP delivery and
school calls. Its two-school fixture drops the first acceptance response.
The saved selection is retried by ID, including when the invitation has
left the pending list. The school verifies the original accepting account.
Cancelling a pending provider link leaves successful school acceptance intact.

In `edaya_frontend/packages/edaya_shared`, run
`flutter test test/social_methods_test.dart` for cancellation, retry, OTP
correction, school confirmation and profile recovery. The social transaction
lasts 15 minutes. OTP, verified contact and MFA proofs expire after five
minutes. An expired contact can be verified again. An expired second factor
requires restarting sign-in. Direct social sign-in directs recovery through
a verified recovery phone or email.
