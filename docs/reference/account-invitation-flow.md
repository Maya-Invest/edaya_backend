# EDaya account invitations — flow for review

**Local implementation reviewed 26 November 2026.** One invitation joins one account to one named staff, teacher, or guardian profile at one school. Staff address it to one email or phone number. Email, SMS, and WhatsApp carry a role-scoped invitation link (`WEBAPP_ORIGIN/invite/{role}/{token}`). The sign-in and business-notification contacts can be different.

**Example.** Staff invite a guardian at phone B. A new guardian taps the invitation link, which opens the EDaya mobile app directly at `/invite/guardian/{token}` via iOS Universal Links or Android App Links. The app verifies the token, shows the school, role, and masked B, and asks the guardian to confirm B and accept terms. Confirming creates the account and links the guardian profile with one invitation message and zero sign-in OTPs. If a session is already open and holds B as a verified sign-in identifier, the user confirms linking in one tap. If a different account is signed in, EDaya warns that continuing will close the current session, signs out, and re-evaluates the link. If an existing account already has B while signed out, its holder signs in normally and then accepts. If B is only a business notification address on an account signed in with A, that account does not qualify as a match. Linking a guardian profile and assigning children are separate school operations.

## End-to-end map

```mermaid
flowchart TD
    S["Staff send, eligible registration, or onboarding"] --> V{"Authorized sender, unlinked target, eligible contact and method?"}
    V -->|No| F["Show failure or skip optional auto-invite"]
    V -->|Yes| P["School commits pending invitation (l1: digest) and encrypted token intent"]
    P --> D["After commit, the worker rechecks eligibility, builds /invite/{role}/{token}, and calls the adapter"]
    D --> H["Staff delivery history"]
    D -->|Message received| E["Recipient taps role-scoped link -> opens Staff Web, EDaya Prof, or EDaya"]
    E -->|Mobile app not installed| FB["Web fallback page validates link and shows App Store / Play Store links (no web acceptance)"]
    E --> R{"Which action do School and Identity allow?"}
    R -->|Invalid or expired| X["Show invalid/expired link screen; ask staff for a new link"]
    R -->|New account| N["Confirm masked contact, review terms, enroll authenticator if required"]
    R -->|Existing, signed out| L["Sign in with required MFA and resume review"]
    R -->|Different account| W["Warn current session will be closed -> sign out and re-verify link"]
    W --> R
    R -->|Verified match| A["1-tap review of school, role and masked contact, then accept"]
    L --> A
    P --> G["Signed-in guardian can also discover a matching pending invitation"]
    G -->|Accept from waiting screen| J["School checks ownership and links the profile once"]
    N --> J
    A --> J
    J -->|New account| I["Identity activates the account and releases its session"]
    J -->|Existing account| B["Load invited workspace"]
    I --> B
    B -->|Loading failed after acceptance| T["Retry workspace loading"]
```

Three records explain most support cases. **Invitation status** tells staff whether the profile can still be claimed. **Delivery status** tells them what happened to the message. The **claim** is the short-lived proof held by a client between code entry and confirmation. A WhatsApp read receipt can coexist with a pending invitation. A guardian can accept from the waiting screen before the message is sent.

Students access EDaya Spark with a guardian-issued code. Registering a student creates the school record. The retirement migration closes pending and reissue-required student invitations and cancels queued work. Accepted memberships and delivery history remain available. [Spark access](../../../edaya_spark/README.md) · [Student invitation retirement](../../package/adaptor-postgres/drizzle/0067_retire_student_invitations.sql)

## 1. How an invitation starts

| Entry point | What happens | Edge to review |
|---|---|---|
| Staff profile → Send invitation | Staff with assignment authority choose email or phone and an eligible method. The saved invitation uses the submitted address. A school owner accepts a staff invitation when their staff profile is designated as pending owner. | Missing, invalid, out-of-school, or already-linked targets cannot be invited. A business address shown as a form suggestion still requires an explicit staff selection. |
| Register staff or guardian | Eligible registration uses the profile’s email. An explicit opt-out, disabled invitations, an existing subject, missing usable email, or missing invitation authority skips the optional invitation. | Once an invitation is admitted, an enqueue failure rolls back registration and invitation together. |
| Create teacher on staff web | The web app registers the teacher first. If **Send invitation** was selected, it issues a separate email invitation command. The API’s teacher registration alone creates the profile. | The teacher can exist after a send failure. Open that teacher’s profile and send the invitation there. |
| Bulk staff onboarding / school provisioning | Onboarding validates the list, prepares staff profiles and permissions, and calls the same email issuance workflow in its transaction. Empty rows are ignored. | Duplicate normalized emails, invalid addresses or roles, the caller’s or owner’s email, or a missing required year or permission preset can reject the batch. Provisioning recovery uses its own request identity. |

School normalizes the address and checks ordinary sign-in eligibility for it. For phone, choices are the intersection of school invitation policy, enabled invitation adapters and destination support. The school default is offered first. Staff may select a different eligible method. The selected method is saved on issuance. A change to the business-notification default or someone’s business phone does not redirect it.

School generates a 256-bit URL-safe token, stores a keyed lookup digest (`l1:...`), and puts the AES-256-GCM encrypted token in the outbox transaction. At dispatch time, the worker builds `${WEBAPP_ORIGIN}/invite/${actorKind}/${token}`. The validity period is **seven days**. Staff see the masked destination, method, expiry and delivery history. They can reissue a fresh link. The recipient gets the clickable link through the chosen transport. [Issuance workflow](../../package/domain-service/src/capabilities/invitations/account-invitation-workflow.ts) · [Automatic registration](../../package/domain-service/src/capabilities/invitations/schedule-account-invitation.ts) · [Bulk onboarding](../../package/domain-service/src/capabilities/onboarding/invite-staff-members.ts) · [Teacher creation on web](../../../edaya_frontend/apps/webapp/src/routes/%28app%29/school/teachers/lib/teacher-detail-mutations.ts)

## 2. Delivery, replacement and expiry

| Situation | Staff-visible or recipient-visible outcome |
|---|---|
| Worker has yet to submit | Delivery is **queued**. The worker reloads the invitation in its school scope and checks the current method before submitting. |
| No invitation arrives, or the recipient deletes the message | Staff check the masked destination, expiry and delivery history. They can reissue to a confirmed contact and method. A successful replacement gives the recipient a fresh code. Staff cannot retrieve the old code. |
| Provider accepts | Delivery becomes **submitted**. Actual receipt and profile acceptance are separate events. |
| Provider rejects | Delivery shows **failed**. A rejection explicitly marked retryable can be attempted again on the same method within the worker’s retry budget. A terminal rejection needs staff action. |
| Submission times out or a worker loses its lease after recording a send in progress | An ambiguous submission is treated as **uncertain**. The worker protects it from automatic duplicate submission. Staff can explicitly reissue if needed. |
| School disallows the saved method, deployment disables its adapter, or the destination is unavailable before dispatch | The unsent delivery is **skipped** with a reason. Re-enabling an adapter leaves closed attempts closed. Staff select a currently eligible method on reissue. |
| WhatsApp sends early, duplicate or out-of-order receipts | Staff history follows the strongest receipt on the current attempt. A failure can change submitted to failed. Delivered or read outranks failure. A late sent receipt cannot undo stronger evidence. |
| Same contact invited by two schools or for two targets | Each invitation has its own code, target, expiry and claim. Accepting one leaves the other independent. The same account can join different schools. Within one school it can hold at most one profile of each role. |
| Staff send again to the same target, or reissue a current invitation | School validates the replacement first. Success creates a fresh invitation and expiry, closes the superseded pending invitation and cancels its unsent work. Its old code and unfinished claims cease to work. Failure leaves the original usable for its remaining lifetime. |
| Staff change the destination | Switching SMS ↔ WhatsApp can retain the saved phone. Switching email ↔ phone requires a value for the new channel. An explicitly unavailable method must be changed. Only the replacement’s contact can redeem the replacement. |
| Staff discover that a valid address belongs to the wrong person | While the invitation is pending, staff can revoke it or reissue to the corrected contact. If it has already been accepted, staff must address the membership through school access management. |
| Staff revoke | The confirmation identifies the recipient and masked destination, initially focuses Cancel and requires explicit confirmation. A pending invitation closes and unsent work is cancelled. Already-submitted messages may still arrive with an unusable code. Repeating a completed revoke is harmless. |
| Invitation expires | Code verification, acceptance of a pending invitation and dispatch check the deadline directly. The expiry job subsequently records **expired** and cancels remaining work. Staff can issue a fresh invitation. |
| Stale history entry or completed invitation | The API permits reissue of the latest expired or legacy **reissue required** record. It rejects reissue of a revoked, superseded or accepted record. Revocation of an accepted record is also rejected. Changes to an accepted membership use school access management. |
| Old link from before cutover | Legacy pending invitations require staff reissue. Old URLs cannot preview or redeem them. Cutover closes queued link deliveries, preserves accepted memberships and sends no replacements. |

The checked-in staging and production configurations disable SMS for every purpose and disable WhatsApp invitations. Email is the configured invitation option in those files. The French and English WhatsApp code templates are proposed pending approval. Local captured transports exercise all three methods. [Dispatch](../../package/adaptor-notify/src/jobs/send-job.ts) · [Receipt projection](../../package/adaptor-postgres/drizzle/0066_invitation_transport_status.sql) · [Legacy cutover](../../package/adaptor-postgres/drizzle/0064_invitation_codes.sql) · [Staging configuration](../../apps/api/config.staging.jsonc) · [Production configuration](../../apps/api/config.production.jsonc) · [WhatsApp catalog](whatsapp-template-catalog.md)

## 3. Link entry and recipient decisions

Staff links (`/invite/staff/{token}`) open in the web browser. Teacher (`/invite/teacher/{token}`) and Guardian (`/invite/guardian/{token}`) links open directly in **EDaya Prof** (`ca.mayainvest.edaya.teacher` / `SQFU4GGCX2.ca.maya-invest.edaya.teacher`) and **EDaya** (`ca.mayainvest.edaya.guardian` / `SQFU4GGCX2.ca.maya-invest.edaya.guardian`) via iOS Universal Links and Android App Links on `app.edayaplus.com` and `staging.app.edayaplus.com`. If a mobile app is not installed, the web fallback page validates the link and displays store download links and instructions to reopen the link after installing (web acceptance is withheld for teachers and guardians). A valid review shows school, role and masked contact without mutating state. The opaque claim lasts **up to 15 minutes**, bounded by the invitation expiry.

| Recipient at review | Next action | What completion requires |
|---|---|---|
| New account, or a recoverable provisional account | **Create account and accept invitation** | Confirm the masked invited contact and review current terms when enforced. A privileged staff invitation can require authenticator enrollment before linking. The invitation link token supplies contact verification with zero extra OTPs even when public registration is closed. |
| Existing account, signed out | **Sign in**, then **Accept invitation** | Ordinary sign-in and any required MFA. Returning to the same in-memory flow preserves the reviewed invitation. |
| Signed in with the invited contact verified | **Accept invitation** (1-tap confirmation) | Any verified sign-in identifier of the matching kind and value qualifies, including a non-primary alias. Privileged staff acceptance also checks session MFA when the deployment requires it. |
| Signed in to a different account | **Close current session and continue** | Explicitly warns that the current session (identifying `currentAccountMaskedContact`) will be closed, signs out, re-verifies the link token, and continues to `register` or `sign_in`. The other account keeps its contacts and memberships. |
| Guardian signed in with a matching verified email or phone | **Accept** a listed invitation from the guardian waiting screen | This separate route uses the existing session and exact verified identifier. Discovery deduplicates invitations across aliases. A missing or nonmatching invitation is unavailable, and a conflicting selected profile in that school can block acceptance. |

**Public API entry points.** Link verification uses `POST /public/invitation-claims/verify` (`{ token }`). Confirmation uses `POST /public/invitation-claims/complete` with the opaque claim and request ID. Guardian discovery uses authenticated `GET /public/me/invitations` and `POST /public/me/invitations/{invitationId}/accept`. [Claim coordinator](../../apps/api/src/identity/invitation-claims.ts) · [School review and redemption](../../package/domain-service/src/services/school-application.ts) · [Guardian session flow](../../apps/api/src/lib/school-api/identity-only-entry.ts)

### Exceptions during review and confirmation

| Condition | What happens and how to continue |
|---|---|
| Typo, different contact, invalidated code, expired invitation or ordinarily consumed code | Public verification returns a common invalid-invitation response. Check the original destination and code. Request reissue if the invitation has closed. |
| Too many verification attempts | Verification is rate-limited by contact and IP. Wait for the limit to clear. Authenticator enrollment has its own attempt limit. |
| Operator pauses invitation issuance and code claims | The global invitation flag blocks new issuance, verification and completion. Disabling an individual delivery method affects submission. An already-delivered code can still be used while the invitation and public claims remain active. |
| Claim expires during sign-in, or the recipient reloads the web page or restarts the app | Enter the contact and original code again while the invitation remains valid. A fresh review requires fresh consent. Mobile also checks that the API origin still matches the review. |
| Terms are loading, unavailable, unchecked, or have changed | New-account confirmation waits for the current document where terms are enforced. A changed version requires review and consent again. A retry of the same claim can retain consent to the same document and locale. |
| Invited staff member is a pending school owner or has elevated grants | With privileged MFA enforced, a new account enrolls and confirms an authenticator before membership is granted. Recovery codes are shown after successful enrollment and completion. A signed-in account lacking the required second factor must complete that step. Accepting a pending owner’s invitation also transfers the school’s pending ownership to that subject. |
| Disabled account or restricted teacher quick-code session | A disabled account follows ordinary account-status rules. Teacher quick-code sessions require ordinary sign-in for claims. The teacher app offers a switch from the quick-code session. |
| Contact was linked to another active account after review | The server requires ordinary sign-in to the account that now owns the contact. A prior **register** screen does not authorize a new session on that account. |
| Profile was removed or linked meanwhile, or the account already holds another profile of the same role in that school | School rechecks target ownership under its lifecycle lock. A conflict stops the new link and preserves the existing membership. Distinct schools can have separate profiles for the same account. |

## 4. Commit, recovery and landing

For new accounts the commit order is **Identity prepares a provisional subject → School links that subject and records acceptance → Identity activates the account and releases the session**. For an existing account, School links the already-authenticated subject. This ordering determines which operation is safe to retry. [Identity registration and session release](../../package/domain-account/src/service.ts) · [Profile uniqueness](../../package/domain-service/src/services/account-linking/link-subject-to-actor.ts)

| Interruption or race | Durable outcome | Recipient’s next step |
|---|---|---|
| School fails before the invitation and delivery intent commit | Neither issuance write survives. | Staff retry issuance. If the response alone was lost, check the profile’s current invitation first. A second successful Send to that target replaces the first code. |
| Identity prepared the subject, then School rolled back | The subject remains provisional and the profile stays unlinked. A later revocation prevents the abandoned claim from granting access. | Retry the same confirmation, or re-enter the still-valid contact and code for a fresh claim. |
| School accepted, then Identity failed before activation | The profile is linked once to the reserved subject. An accepted invitation has a narrow recovery path while that exact subject remains provisional and the invitation is within its original validity. | Resume confirmation or re-enter the original contact and code to finish activation. |
| Double tap, duplicate confirmation, or lost response | School serializes target transitions. Identity can replay the original completed request while its claim and session remain valid. A different request ID on an existing registration checkpoint conflicts. | Retry with the same claim and request ID while the outcome is unknown. After activation, a fresh code review is ordinarily closed. |
| Staff revoke or reissue while a recipient confirms | The lifecycle lock orders the two changes. A closure committed first stops the stale confirmation. Acceptance committed first prevents staff from revoking or reissuing the accepted record. | Refresh the current status before taking another action. |
| Acceptance succeeded but workspace loading failed | Membership remains accepted. | Retry loading the workspace. The client keeps the accepted result for this step. |

| Surface | Entry and landing |
|---|---|
| Recipient web | **I have an invitation** is available at sign-in and from the signed-in account menu. Web accepts all three roles. Staff enter the invited school. For teachers and guardians, the staff web app ends its session and returns to sign-in with role-specific guidance. |
| Teacher mobile | Entry is available from login, the live Profile screen and Home with no teaching assignment. The shared form opens outside the workspace shell. Successful completion selects the invited school and teacher profile. |
| Guardian mobile | Entry is available from login and the waiting screen. Code acceptance selects the invited guardian profile. The waiting screen also lists matching pending invitations for authenticated acceptance by ID. An accepted guardian may still wait for the school to associate a child. |
| Wrong mobile app | Review names Teacher or Guardian when the sibling app is needed. Staff recipients are directed to the web. The wrong app withholds the acceptance action, leaving the code usable in the correct place. |

[Web recipient screen](../../../edaya_frontend/apps/webapp/src/routes/invite/+page.svelte) · [Non-staff web landing](../../../edaya_frontend/apps/webapp/src/lib/auth/leave-staff-webapp.ts) · [Shared mobile form](../../../edaya_mobile/packages/edaya_shared/lib/src/features/invite/invitation_page.dart) · [Guardian waiting screen](../../../edaya_mobile/apps/guardian/lib/features/waiting/waiting_for_students_controller.dart)

**UI review checkpoints.** In French and English, follow one form at a time. Paste the code with and without its hyphen. Check that keyboard or screen-reader focus reaches the review, inline errors are announced, and a fresh review starts with unchecked terms even for the same contact. On mobile, check 48 dp tap targets and 200% text. On web, test keyboard-only revocation and confirm that cancelling returns to the profile without closing the invitation. [Web UI spec](../../../edaya_frontend/docs/specs/route-state-spec.md) · [Shared mobile UI spec](../../../edaya_mobile/docs/specs/shared-components-spec.md) · [Teacher entry points](../../../edaya_mobile/docs/specs/teacher-shell-spec.md)

## 5. Decisions for review

| Review item | Why it matters |
|---|---|
| **Update the recipient help guide before release.** | The French guide still directs families to open an invitation link and resume it after switching accounts. Both instructions conflict with the code-entry flow. [Current guide](../../../edaya_docs/docs/fr/bien-demarrer/invitation.md) |
| **Agree on the recovery instruction after seven days.** | If School accepted but Identity never activated the provisional subject, recovery using the original code ends at the invitation deadline. Staff cannot reissue an accepted invitation. A support procedure or another recovery route needs an explicit decision for this combination. |
| **Make teacher partial success clear to staff.** | Teacher creation and its optional email send are separate requests. If the second fails, the teacher already exists. The appropriate retry is sending from the existing profile. [Teacher creation](../../../edaya_frontend/apps/webapp/src/routes/%28app%29/school/teachers/lib/teacher-detail-mutations.ts) |
| **Choose the staff action for an expired invitation.** | The API supports reissuing a current expired record. The profile card fetches pending or legacy reissue-required records. After expiry is recorded, the card can offer a fresh Send while history shows Expired. Align the visible action with the intended support instructions. [Staff lookup](../../../edaya_frontend/apps/webapp/src/lib/api/invitation-data.ts) |
| **Review the non-staff web handoff.** | A new teacher or guardian can join using one message on web, then need a separate ordinary sign-in in the mobile app. Starting in the intended app gives the continuous sign-in-to-workspace experience. Confirm that the recipient instructions make this clear. |
| **Qualify the remaining combinations.** | Exercise a positive verified-phone guardian discovery **and acceptance by ID** through a real client. The code-redemption test for a WhatsApp guardian exercises a different route. Qualify real email delivery and approved French and English WhatsApp templates separately from captured local delivery. |

## Regression evidence


| Evidence | Cases it exercises |
|---|---|
| [Generated-client invitation journey](../../tooling/integration-tests/src/routes/test-account-invitation-link.integration.test.ts) | Three role and method combinations — staff by email, teacher by SMS and guardian by WhatsApp. The API also rejects attempted student invitations. Checks include exact destinations, zero sign-in OTP calls for new accounts, wrong account, stale reissue, cross-store interruptions and receipt ordering. |
| [School workflow tests](../../package/domain-service/tests/services/workflows/account-invitation-workflows.integration.test.ts) and [expiry job](../../package/domain-service/tests/cron/expire-account-invitations.integration.test.ts) | Registration rollback, separate invitations for the same contact across schools, invalid reissue, legacy records, target conflicts, ownership transfer and expiry. |
| [Guardian session route tests](../../apps/api/tests/routes/test-session-invitation-routes.test.ts) | Authentication, verified email aliases, matching acceptance, unavailable invitations and conflicting selected actor. |
| [Identity](../../apps/api/src/identity/tests/account-auth.integration.test.ts), [native concurrency](../../tooling/integration-tests/src/native/onboarding-invitation-integrity.test.ts) and [outbox](../../tooling/integration-tests/src/native/notification-outbox.test.ts) | Provisional and ordinary registration races, authenticator enrollment and subsequent sign-in, competing sends and accepts, leases, transport receipts and disable/re-enable. |
| [Staff browser](../../../edaya_frontend/apps/webapp/tests/integration/student-profile-browser.ts), [staff state](../../../edaya_frontend/apps/webapp/tests/unit/account-linking.test.ts), [web consent](../../../edaya_frontend/apps/webapp/tests/integration/support/phone-invitation.ts) and [mobile consent](../../../edaya_mobile/packages/edaya_shared/test/invitation_page_test.dart) | Legacy badge, revoke focus/cancel/confirm, failed reissue preserving the draft and original record, role mismatch, French and English consent, paste, keyboard focus and large text. |
| [Teacher journey](../../../edaya_mobile/apps/teacher/test/integration/teacher_auth_integration_test.dart) and [guardian journey](../../../edaya_mobile/apps/guardian/test/integration/guardian_session_integration_test.dart) | Existing-account sign-in detour and invited teacher profile selection, signed-in teacher entry points, and new guardian acceptance from one captured invitation message. |
