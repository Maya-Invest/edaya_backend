# Messaging delivery

| Workflow | Owner | Delivery | Destination |
| --- | --- | --- | --- |
| OTP | Identity | Email, WhatsApp or SMS | The login identifier being verified |
| Invitation | School | Staff-selected email, WhatsApp or SMS | The normalized contact saved on the invitation |
| Business notification | School | Automatic inbox, optional email, phone and push | The authorized profile’s school inbox, effective business contacts and registered installations |

## Ports and adapters

Identity defines `OtpEmailPort` and `OtpPhonePort`. School defines `InvitationEmailPort`, `InvitationPhonePort`, `BusinessEmailPort`, `BusinessPhonePort` and `BusinessPushPort`. Each provider package implements the relevant ports separately and owns formatting and submission. The SMS package routes to Africa’s Talking internally. The API composes eligible adapters by workflow and user-facing method. Operators configure `DISABLED_MESSAGING_ADAPTERS` with a comma-separated list of methods or qualified entries such as `invitation.whatsapp`.

## Destinations and policy

Identity resolves each sign-in contact to its verified messaging primary. A sole verified identifier is eligible automatically. Multiple verified identifiers require a primary selection. An OTP challenge binds to its original login identifier. An explicit switch to another eligible phone method uses the existing challenge cooldown and quotas.

Each teacher or guardian profile independently selects a sign-in or verified custom email and phone. Changes to a custom destination take effect after verification in that school, profile and account. Guardian alternative phones can be selected explicitly. Staff configure allowed and default phone methods separately for business notifications and invitations. An explicit recipient preference stays pinned when the school changes its default. Automatic onboarding remains email-first. Staff validate the invitation method and destination before superseding a pending invitation. Acceptance requires a matching verified account identifier.

## School transaction and dispatch

School persists one inbox delivery per event and authorized recipient profile under its source key. It writes external intents through `@edaya/adaptor-notify` in the same transaction. Dispatch runs after commit. Every attempt rechecks school membership, source visibility, event policy, recipient preferences and the effective destination. Guardian attendance and academic checks use the exact student relationship. Announcements recheck their publication and audience. Invitation dispatch reloads the pending invitation, expiration, school policy and destination.

School supplies rendered school copy and structured event variables. Inbox and push use the base message, email uses the rich message, and SMS uses the simple message. WhatsApp maps event variables to ordered provider template parameters in French and English. School channels restricted to inbox and push retain that restriction.

## Submission and receipts

The dispatcher commits a lease-fenced sending marker and attempt reference before external I/O. It tracks push by installation. An accepted or uncertain attempt cannot trigger automatic resubmission. A definitive temporary rejection can retry within the job budget. Disabling a method closes unsent work with a skip reason, and other eligible channels continue independently. Persisted attempts retain the method, destination or installation, provider reference and outcome.

The signed `/auth/edaya/whatsapp/webhook` endpoint checks the configured sender and correlates the opaque attempt reference to Identity or School. Duplicate, early and out-of-order callbacks reconcile against the attempt. Provider read receipts update transport history. Inbox reads and invitation acceptance have their own user actions.

## Configuration and migrations

Apply Identity migration `0004_messaging_primary` and School migration `0063_messaging_delivery` using their respective journals. School migration preserves existing custom destinations and opt-outs and pins legacy SMS preferences to SMS. Old rendered jobs keep their original method.

The checked-in staging and production configuration disables SMS for all purposes and disables school WhatsApp for invitations and business events. Africa’s Talking remains implemented. Enabling school WhatsApp for either purpose requires the approved French and English catalog for that purpose. Each entry records the approved name, language and ordered parameter keys. Invitation URL buttons append the relative invitation path to the origin by default. An approved fixed URL prefix can be supplied in `buttonBaseUrl` and must cover the issued link. The root prefix covers both guardian and teacher links. Local payload fixtures exercise 28 business mappings and four OTP or invitation mappings. Provider approval and device-link qualification happen separately.

## Tenant-bound storage and recovery

Migration `0016_notification_tenants` separates the application `delivery_id` from the transport key, encoded as `notify:` plus a JSON tuple of job kind, tenant and delivery ID. Recipient/channel history moves with the job key, including successful channels and provider message IDs. Orphan history aborts migration before any change. Command-owned destinations use `(tenant, subject_id)`; removing an invitation destination cannot remove another school's destination. Device lookup, registration and removal all require the authoritative school. Cancellation and reconciliation also carry school scope through the domain gateway.

School delivery resolves the current source/profile using the original application ID. Email correlation, push links and delivery events keep that original ID. Historical `auth_otp` job rows may still exist; the school API no longer enqueues them. Provider and storage failures expose stable codes rather than exception text or device tokens. Storage failures propagate so transactional callers can roll back and cron can retry.

Each notification job has payload version 1 and at most five claims. An unsupported version or exhausted attempt budget becomes `dead`, including a worker interrupted during its final lease. Renewal, channel receipt updates and final completion require the current unexpired lease. Completed channels are skipped on retry. A provider may already have accepted a send before lease expiry or a lost response; retry cannot guarantee exactly-once network delivery.

Migration `0061_notification_delivery_events` stores pending school status updates alongside the completed provider attempt. The dispatcher acknowledges each batch after the school applies it. If the update fails or the dispatcher restarts, the scheduler retries the batch independently of the provider attempt budget.

Existing device tokens have no reliable school provenance. Migration preserves them in `notify.devices_unscoped_legacy` but the dispatcher never reads that table. Mobile clients re-register on authenticated session restoration/sign-in, even if Firebase returns the same token. Tokens are no longer printed in mobile logs. During paused cutover, confirm registration and actual push delivery in each required school before declaring the device migration qualified. The legacy table is cutover recovery data only: keep it under the same restricted access as credentials, and remove it after the verified cutover recovery window is closed by the release operator. No automatic reassignment or legal retention period is inferred.

Pause sends before changing key formats and reconcile pending/uncertain provider attempts against provider history. Resume only with the matching migrated backend and updated clients. Sent channel receipts prevent ordinary resends, but migration cannot determine whether an unacknowledged external attempt succeeded. Deployment and real-device/provider evidence remain Plan 06 requirements.

Provider channel identities are SHA-256 digests of the transport job, subject and channel tuple. Email correlation carries the original delivery ID, subject and school. Provider bounce text is reduced to a stable failure code before returning a domain delivery event.
