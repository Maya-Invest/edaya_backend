# System Upgrade Proposal: EDaya Multi-Region & Open Platform Architecture

**Repositories:** `edaya_backend`, `edaya_frontend` (`apps/webapp`, `apps/webadmin`, `packages/web-auth`), `edaya_mobile` (`apps/guardian`, `apps/teacher`, `packages/edaya_auth`, `packages/edaya_shared`, `packages/edaya_api_client`)  
**Runtime Stack:** Cloudflare Workers, Hono + `@hono/zod-openapi`, First-Party `@edaya/account` Identity Engine (WebCrypto OTP, TOTP MFA, `jose` ES256 JWKS, Native OAuth 2.1), PostgreSQL (provider-agnostic via Cloudflare Hyperdrive; Neon default) + Drizzle ORM, Cloudflare R2, D1 (`SCHEDULER_DB`), Cloudflare Queues + DLQs, Cloudflare Browser Rendering, Terragrunt / Terraform  
**Date:** December 2026  
**Status:** Canonical Architecture & Upgrade Specification (replaces earlier draft)

---

## 1. Executive Summary & Baseline Gap Analysis

EDaya currently deploys a single backend Worker per environment (`edaya_backend/apps/api` at `https://api.edayaplus.com` and `https://staging.api.edayaplus.com`) that serves both Identity (`/auth/edaya/*`) and School/Platform operations (`/core/*`). While the codebase already physically separates its Identity PostgreSQL database (`HYPERDRIVE_AUTH`) from its School PostgreSQL database (`HYPERDRIVE`) and enforces strict hexagonal boundaries (`0` dependency-graph exceptions in `tooling/repo`), running a single monolithic API and a single Francophone-oriented academic pipeline creates three structural bottlenecks as EDaya expands beyond its Côte d'Ivoire pilot:

1. **Divergent Academic Systems:** West Africa Francophone, West Africa Anglophone, North American K–12, and International/IB schools differ fundamentally in enrollment structure, grading mechanics, promotion logic, and official transcripts. Attempting to force all four into a single one-size-fits-all academic schema will create brittle, leaky abstractions.
2. **Data Residency & Blast Radius:** Storing all schools and global platform administration records inside one regional PostgreSQL database prevents regional data-residency commitments (e.g., North America / Europe) and exposes every market to localized traffic spikes (e.g., end-of-term report card rendering or bulk notifications).
3. **Open Platform & Ecosystem Extensibility:** First-party sibling apps such as **EDaya Spark** (AI student coach) and future third-party partners need standardized, revocable, user-delegated access (OAuth 2.1) and signed event delivery (webhooks) rather than bespoke shared-secret routes (`/internal/edaya-spark/resolve-guardian`) or broad school-wide machine keys (`s2s_live_`).

### Proposed Solution

Transition EDaya to a **Global Control Plane (`auth.edayaplus.com`) + Identical Regional Domain Planes (`api-<zone>.edayaplus.com`)** architecture with:

- **Decoupled Hosting Zones vs. Academic Systems:** Deploy one identical `apps/regional-api` Worker codebase per geographic/residency zone (`wa-1`, `na-1`, `eu-1`). Treat the academic system (`wa-fr`, `wa-en`, `na-k12`, `ib`) as a **school-level, year-versioned policy** implemented behind explicit domain boundary ports — so any school archetype (including IB or bilingual schools) can reside in any geographic zone.
- **Zero-Lock-In First-Party Identity (Retiring Better Auth):** Drop Better Auth altogether (`package/adaptor-auth` and `package/adaptor-auth-better-auth`). Replace its narrow OTP wrapper (and `AsyncLocalStorage` hacks) with native WebCrypto HMAC OTP inside `@edaya/account`, keeping EDaya's proven sessions, TOTP MFA, 5-minute ES256 JWKS, teacher quick-login codes, and WhatsApp receipt/quota machinery intact — and build a focused, standards-compliant OAuth 2.1 (Auth Code + PKCE) module natively on Control Plane in Phase 2. Future Passkeys (`@simplewebauthn/server`) or enterprise OIDC SSO plug cleanly behind `AuthenticationProviderPort`.
- **Hybrid Stateless Verification + Push Revocation:** Regional Workers validate 5-minute ES256 JWTs at the edge via cached JWKS (zero per-request Control Plane calls for ordinary traffic), paired with push-based revocation tombstones over Cloudflare Service Bindings and live RPC checks strictly for high-sensitivity privileged actions.
- **Plane-Owned Async Queues & Open Platform:** Preserve EDaya's transactional outbox (`command_outbox`), D1 scheduler, and in-house `@edaya/adaptor-notify` + `@edaya/adaptor-docs`, evolve into workload-isolated Cloudflare Queues + DLQs per plane, and expose OAuth 2.1 + signed regional webhooks for EDaya Spark and external partners.

### Baseline Reality vs. Earlier Draft (Gap Closure Matrix)

The table below reconciles assumptions from the earlier external draft against the verified state of `edaya_backend`, `edaya_frontend`, and `edaya_mobile`:

| Area | External Draft Assumption | Actual Codebase Baseline (`HEAD`) | Target Architecture Decision |
| --- | --- | --- | --- |
| **Repositories & Clients** | `edaya_web`, `edaya_mobile`, `edaya_backend` | 3 repos: `edaya_backend` (`apps/api`, 19 `package/*`), `edaya_frontend` (`apps/webapp`, `apps/webadmin`, `packages/web-auth`), `edaya_mobile` (Flutter + **Levit** + Melos: `apps/guardian`, `apps/teacher`, Drift SQLite offline outbox; no student mobile app) | Keep 3-repo structure; add `apps/control-plane`, `apps/regional-api`, and `package/academic-*` inside `edaya_backend`; update all 4 client apps (`webapp`, `webadmin`, `guardian`, `teacher`). |
| **Hostnames** | `auth.edaya.app`, `api-wa-fr.edaya.app` | Production uses `edayaplus.com` (`api.edayaplus.com`, `app.edayaplus.com`, `admin.edayaplus.com`) | Standardize on `auth.edayaplus.com` + `api-<zone>.edayaplus.com` (`api-wa-1.edayaplus.com`, `api-na-1.edayaplus.com`); keep `api.edayaplus.com` as a transitional compatibility proxy. |
| **Regional vs. Academic Coupling** | Separate Worker builds per market (`apps/regional-wa-fr` + `domain-wa-fr`) | Single `apps/api` with hardcoded `'CI' \| 'FR'` onboarding and Francophone numeric grading | **Decouple:** One identical `apps/regional-api` deployed per geographic zone; school selects its academic system adapters at creation via boundary ports. |
| **Auth, Sessions, TOTP & OAuth** | Better Auth owns sessions/JWT (15m)/OAuth 2.1 | Better Auth (`1.7.3`) is only a hacked OTP wrapper (`AsyncLocalStorage`, sessions immediately deleted; `twoFactor` does not even trigger on OTP; `jwt` has no dynamic `resource` audience); `@edaya/account` already owns sessions, TOTP, 5-min ES256 JWTs, teacher quick codes, quotas, WhatsApp receipts | **Drop Better Auth completely.** Replace its OTP wrapper with native WebCrypto OTP inside `@edaya/account`, shard the global `edaya:account-auth` advisory lock, keep `@edaya/account` as the first-party auth engine, and build native OAuth 2.1 (Auth Code + PKCE) on Control Plane in Phase 2. |
| **Platform Admin (`webadmin`)** | Control Plane owns SaaS admin & billing | `platform_users`, `administration_records`, `organizations`, `support-cases/grants`, `platform_usage_daily` currently live inside the **School DB** | Move global platform state & summary projections to Control Plane DB; keep regional school grants/support consents/audit in Regional DB; dispatch commands via Service Binding RPC. |
| **Academic Data Model** | Universal `course_section_id`-first enrollments + JSONB `term_results` | `ClassGroup` is `notNull()` across schedules/attendance/assessments/reports; `StudentSubjectEnrollment` sits under `StudentClassEnrollment`; `0070` removed non-numeric fields; single school-wide 1-week `period_definitions` grid & 2-layer (`teacher`, `class_group`) solver | **5 Boundary Ports (no one-size-fits-all):** Shared universal anchor tables + 1:1 system-specific extension tables behind `RosterAndPlacementPort`, `AssessmentAndGradingPort`, `ProgressionAndTranscriptPort`, `CurriculumTemplatePort`, and `SchedulingPolicyPort` (with universal `LessonSession` execution). |
| **Messaging & Realtime** | Knock/Novu, Africa's Talking, PartyKit | Custom in-house `@edaya/adaptor-notify` (Cloudflare Email, FCM v1, Meta WhatsApp, Africa's Talking SMS); no WebSockets/PartyKit (visibility-aware polling + FCM refresh + Teacher Drift outbox) | **Drop Knock/Novu and PartyKit.** Retain `@edaya/adaptor-notify`, polling + FCM, and Teacher Drift outbox (already tagged with `origin`). |
| **Database & Ports Layout** | Neon PostgreSQL, centralized `packages/ports` & `packages/db` | Provider-agnostic PostgreSQL via Cloudflare Hyperdrive (`drizzle-orm`), PGlite locally; **consumer-owned ports** enforced by `tooling/repo` (`0` exceptions) | Preserve consumer-owned ports & `tooling/repo` rules; keep Postgres provider-agnostic behind Hyperdrive (Neon as default regional provider, swappable via Terragrunt). |
| **Async Jobs & IaC** | Regional Cloudflare Queues + Terragrunt | Postgres `command_outbox` + D1 `SCHEDULER_DB` + Cron + single `CRON_JOBS` queue; Wrangler-only (`wrangler.jsonc`, no Terragrunt) | Preserve `command_outbox` + D1 scheduler; split plane-owned workload queues (`notifications`, `documents`, `webhooks`, `cron`) + DLQs; adopt Terragrunt/Terraform importing existing Wrangler resources. |
| **EDaya Spark Integration** | New OAuth 2.1 + webhooks from scratch | Existing `s2s_live_` keys auto-provisioned at onboarding (`edaya-spark-onboarding.ts`) + legacy `POST /internal/edaya-spark/resolve-guardian`; `webadmin` controls gated pending Spark repo | Narrow legacy S2S scopes immediately; introduce OAuth 2.1 + signed regional webhooks; migrate Spark incrementally and retire legacy routes only after qualification parity. |

---

## 2. Target System Topology & Ownership Boundaries

### 2.1 High-Level Architecture

```mermaid
flowchart TB
    subgraph Clients["Unified Region-Agnostic Clients"]
        WA["edaya_frontend: apps/webapp<br/>(app.edayaplus.com)"]
        ADM["edaya_frontend: apps/webadmin<br/>(admin.edayaplus.com)"]
        MOB_G["edaya_mobile: apps/guardian<br/>(Flutter + Levit)"]
        MOB_T["edaya_mobile: apps/teacher<br/>(Flutter + Levit + Drift Outbox)"]
        SPARK["EDaya Spark / Partners<br/>(OAuth 2.1 + S2S + Webhooks)"]
    end

    subgraph Compat["Transitional Facade (Retires after client cutover)"]
        LEGACY["api.edayaplus.com<br/>(apps/edge-compat-proxy)"]
    end

    subgraph CP["Global Control Plane (auth.edayaplus.com)"]
        CPW["apps/control-plane Worker<br/>• @edaya/account (WebCrypto OTP, Sessions, TOTP, ES256 JWKS, Native OAuth 2.1)<br/>• School Discovery & Tenant Registry<br/>• Invitation Claims & WhatsApp Webhook Router<br/>• Global Platform Admin & SaaS Billing"]
        CPDB[("Control Postgres<br/>(via Hyperdrive)<br/>identity.*, control.*")]
        CPD1[("Control D1<br/>SCHEDULER_DB")]
        CPQ["Control Queues + DLQs<br/>auth-ops | billing | provisioning"]
    end

    subgraph ZoneWA["Regional Zone: wa-1 (api-wa-1.edayaplus.com)"]
        RW1["apps/regional-api Worker (Identical Build)<br/>• Local RBAC & School Operations<br/>• Academic System Adapters (wa-fr, wa-en, na-k12, ib)<br/>• adaptor-notify & adaptor-docs<br/>• Webhook Dispatcher"]
        RDB1[("Regional Postgres (wa-1)<br/>(via Hyperdrive)")]
        RR21[("Regional R2 (wa-1)")]
        RD11[("Regional D1<br/>SCHEDULER_DB")]
        RQ1["Regional Queues + DLQs<br/>notifications | documents | webhooks | cron"]
    end

    subgraph ZoneNA["Regional Zone: na-1 (api-na-1.edayaplus.com)"]
        RW2["apps/regional-api Worker (Identical Build)"]
        RDB2[("Regional Postgres (na-1)<br/>(via Hyperdrive, NA pinned)")]
        RR22[("Regional R2 (na-1)<br/>(NA jurisdiction)")]
        RQ2["Regional Queues + DLQs"]
    end

    WA & ADM & MOB_G & MOB_T & SPARK -->|"Auth, Discovery, OAuth 2.1, Global Admin"| CPW
    WA & MOB_G & MOB_T & SPARK -->|"ES256 Bearer JWT -> region_api_url"| RW1
    WA & MOB_G & MOB_T & SPARK -->|"ES256 Bearer JWT -> region_api_url"| RW2
    ADM -.->|"Masked Support-Grant JWT (Direct)"| RW1
    ADM -.->|"Masked Support-Grant JWT (Direct)"| RW2
    LEGACY -.->|"Transitional Route"| CPW & RW1

    CPW <-->|"Cloudflare Service Bindings<br/>(Named WorkerEntrypoint RPC)"| RW1
    CPW <-->|"Cloudflare Service Bindings<br/>(Named WorkerEntrypoint RPC)"| RW2

    CPW --> CPDB & CPD1 & CPQ
    RW1 --> RDB1 & RR21 & RD11 & RQ1
    RW2 --> RDB2 & RR22 & RQ2
```

### 2.2 Plane Ownership Matrix

Every persistent table and infrastructure resource has **exactly one** owning plane. Cross-plane SQL joins and distributed 2PC transactions are forbidden.

| Plane | Hostname & Worker | Authoritative State & Storage | Explicit Non-Responsibilities |
| --- | --- | --- | --- |
| **Global Control Plane** | `auth.edayaplus.com` (`apps/control-plane`) | • **`identity.*`** (canonical `account_id`, multi-identifier verified emails/phones, opaque sessions, TOTP MFA & recovery codes, WebCrypto OTP challenges/receipts/cooldowns/quotas, ES256 JWKS signing keys, legal terms acceptances, invitation redemptions, notification locales, teacher quick-code index, native OAuth 2.1 `oauth_clients` / `oauth_authorization_codes` / `oauth_grants`)<br/>• **`control.*`** (`deployments` / zone registry, `tenants` [`school_id → zone_id, region_api_url, academic_system_id, status`], `organizations`, `user_school_links` discovery index + `requires_privileged_totp` projection, `platform_users`, global platform settings, `creation_invitations`, SaaS subscriptions & billing, eventually-consistent school/usage summary projections, `platform_command_receipts` / `platform_command_audit`)<br/>• Control D1 scheduler & Control Queues (`auth-ops`, `billing`, `provisioning`) | **Zero school roles or permissions.** Zero student/guardian/grade/attendance/fee PII. Zero school-level notification bodies or school documents. |
| **Regional Domain Plane** (1 stack per zone: `wa-1`, `na-1`, `eu-1`) | `api-<zone>.edayaplus.com` (`apps/regional-api`) | • **Regional School Postgres**: `schools`, `staff_members`, `teachers`, `guardians`, `students`, local RBAC (`staff_permission_assignments`, `staff_permission_profiles`), academic core + system extension tables, attendance, discipline, finance (`fees`, `billing`, `payments`), `notify.*` (templates config, recipients, devices, jobs, delivery receipts), `s2s_clients`, regional `support_grants`, `command_receipts` / `command_audit` / `command_outbox`, `webhook_subscriptions`, `webhook_deliveries`, `session_revocation_tombstones`<br/>• **Regional R2**: school logos/stamps, student portraits, generated PDFs, import artifacts<br/>• **Regional D1 (`SCHEDULER_DB`)** & **Regional Queues** (`notifications`, `documents`, `webhooks`, `cron` + DLQs) | Does not mint human auth sessions, does not store TOTP secrets or global OAuth client registries, does not accept requests for any `school_id` not owned by this zone. |

### 2.3 Client Bootstrap, Multi-Region Switching & Cutover Mechanics

While both `edaya_frontend` (`createAccessTokenManager`) and `edaya_mobile` (`AuthClient.getAccessToken({ resource })`) already cache JWTs keyed by canonical origin, **their client factories, CORS/cookie policies, and offline storage currently assume a single static origin** and require explicit cutover upgrades:

1. **Authenticate on Control Plane (`auth.edayaplus.com`):**
   - **Web (`webapp`, `webadmin`):** Host-only cookie session (`__Host-edaya_session; Path=/; HttpOnly; Secure; SameSite=Lax`) on `auth.edayaplus.com` via `packages/web-auth`. Because `__Host-` cookies cannot cross subdomains, **all cookie-reading/writing flows (including `/public/invitation-claims/{verify,complete}`) MUST terminate on `auth.edayaplus.com`**.
   - **CORS & Origin Policy Hygiene:**
     - Regional APIs MUST set `credentials: false` (Bearer-only, never cookies) and explicitly reject untrusted origins rather than falling back to `allowedOrigins[0]` (`apps/api/src/http/cors.ts`).
     - Align `identity/request-policy.ts` with `identity/cors.ts` for local multi-port dev (consistent `localhost` — never mixing `127.0.0.1` and `localhost`, which breaks `SameSite=Lax`).
     - Avoid cross-site `*.pages.dev` preview hosts for cookie-authenticated staging tests (use `*.staging.edayaplus.com` preview subdomains so schemeful same-site holds).
   - **Mobile (`guardian`, `teacher`):** Native renewal credential stored in `FlutterSecureStorage` (`x-edaya-client: native`), sent strictly to `auth.edayaplus.com`. Teacher quick-login codes authenticate at `POST https://auth.edayaplus.com/auth/edaya/teacher-code`.
2. **Discover Schools & Target Origins (`GET https://auth.edayaplus.com/auth/edaya/discovery`):**
   - Returns the user's linked schools from `control.user_school_links` joined with `control.tenants`:
     ```json
     {
       "accountId": "acc_01J...",
       "platformOperator": false,
       "schools": [
         {
           "schoolId": "sch_01J...",
           "displayName": "Collège Saint-Michel",
           "zoneId": "wa-1",
           "regionApiUrl": "https://api-wa-1.edayaplus.com",
           "academicSystemId": "wa-fr",
           "actorKinds": ["guardian"],
           "status": "active",
           "linkVersion": 4
         }
       ]
     }
     ```
   - Clients validate `regionApiUrl` against a trusted origin allowlist pattern (`^https://api-[a-z0-9-]+\.edayaplus\.com$`, plus configured staging/local overrides in dev builds).
   - **Security Invariant:** `user_school_links` is a **routing hint only** — it never grants access. A stale link cannot authorize a regional call.
3. **Mint Origin-Pinned Access Token (`POST https://auth.edayaplus.com/auth/edaya/access-token`):**
   - Client requests `{ resource: "https://api-wa-1.edayaplus.com" }` (or `{ resource: "https://api-wa-1.edayaplus.com/teacher" }` for teacher quick-login sessions, or `{ resource: "https://auth.edayaplus.com/platform" }` for `webadmin`).
   - Control Plane verifies `resource` is a registered deployment origin and mints a **5-minute ES256 JWT** (`aud = resource`, `sub = canonical account_id`, `sid`, `amr`, `mfa_time`, optional `teacherScope`).
4. **Bind Regional Transport & Resolve Local Profiles:**
   - **Web (`edaya_frontend`):** Replace all 11 compile-time `PUBLIC_API_URL` call sites (including `private-image.ts`, `profile-photo-upload.ts`, `open-download.ts`, `onboarding/dataset-queries.ts`, and `webadmin/src/lib/api/client.ts`) with `PUBLIC_AUTH_URL` for Control Plane calls + dynamic `getRegionalClient(regionApiUrl)` / origin-parameterized `createApiBearerFetch(regionApiUrl)`.
   - **Mobile (`edaya_mobile`):** Refactor `createEdayaSchoolClient` (`packages/edaya_shared/lib/src/access/school_client.dart`) to accept an explicit `baseUrl` parameter instead of reading singleton `ApiBaseUrlConfig.apiBaseUrl`.
5. **Cross-Region School Switching, Multi-Zone FCM & Safe Offline Migration:**
   - **Web (`webapp`):** `switchActiveSchool(schoolId)` resolves target `regionApiUrl`, reuses/mints an origin-keyed JWT, clears `PageQueryCache`, `DirectoryCache`, and `studentPortraitCache`, and re-bootstraps against the new origin.
   - **Mobile Guardian (`apps/guardian`):** `ChildPicker` creates per-zone clients via `createEdayaSchoolClient(baseUrl: regionApiUrl)` to fetch children across zones in parallel. `FcmPushNotificationService` registers/unregisters push tokens across **every distinct discovered `regionApiUrl`** (not just the currently active zone) so multi-zone parents receive notifications from all schools.
   - **Mobile Teacher (`apps/teacher`) — Mandatory Offline Origin Migration:** Because `DriftTeacherOutboxStore._scope()` filters rows by `row.origin.equals(context.origin)` and `SessionLogbookDraftStorage` keys drafts by `context.origin`, upgrading `api.edayaplus.com` → `api-wa-1.edayaplus.com` would otherwise silently orphan every unsynced draft! Therefore:
     1. Pass `identity.origin` into `createEdayaSchoolClient(baseUrl: identity.origin)` inside `prototype_module.dart` so every queued row replays strictly to its recorded origin.
     2. On first bootstrap after upgrade (post-discovery), run an idempotent local migration rewriting `TeacherOutboxRows.origin` and `SessionLogbookDraftStorage` keys from retired `https://api.edayaplus.com` to the discovered `regionApiUrl` for each row's `schoolId` (or drain pending `api.edayaplus.com` rows through `edge-compat-proxy` before migrating).
     3. Handle `edaya_auth_renewal_origin_v1` explicitly during cutover (either accept a one-time controlled re-login notice when moving `api.edayaplus.com` → `auth.edayaplus.com`, or support an explicit one-time credential handoff before retiring the legacy origin).
6. **Transitional Cutover (`api.edayaplus.com`):**
   - `api.edayaplus.com` runs as `apps/edge-compat-proxy`: routes `/auth/edaya/*`, `/public/invitation-claims/*`, and `/.well-known/jwks.json` to `apps/control-plane`, and routes `/core/*` by resolving `X-School-Id` (or default profile) to the owning regional Worker via Service Binding.
   - Enforce a published minimum mobile app version and sunset date; verify zero pending legacy outbox traffic before retiring `api.edayaplus.com`.

---

## 3. Security, Identity & Cross-Plane Auth Architecture

### 3.1 First-Party Identity Architecture (Dropping Better Auth)

An adversarial audit of `better-auth@1.7.3` confirmed that Better Auth is currently only a hacked OTP wrapper (`AsyncLocalStorage` interception, plaintext phone-row overwriting, immediate `deleteSession`), and its built-in plugins (`twoFactor`, `jwt`, `bearer`) are structurally incompatible with EDaya's live contracts (`twoFactor` ignores OTP routes, `jwt` has no dynamic `resource` audience, `bearer` breaks native opaque tokens, and zero built-in equivalent exists for WhatsApp receipts, multi-identifier accounts, composite quotas, terms versioning, or teacher quick codes).

**Decision:** Drop `better-auth`, `package/adaptor-auth`, and `package/adaptor-auth-better-auth` completely, and standardize on EDaya's proven **`@edaya/account` (`identity.*`)** first-party identity engine:

> **Zero-Lock-In & Clean Boundary Invariant:**  
> Every regional database, school profile (`staff_members.subject_id`, `teachers.subject_id`, `guardians.subject_id`, `students.subject_id`), `platform_users.subject_id`, and audit record references **only EDaya's canonical `account_id`**. All authentication methods (WebCrypto OTP, TOTP MFA, Teacher Quick Codes, future Passkeys via `@simplewebauthn/server`, or enterprise OIDC SSO via `arctic`/`jose`) sit cleanly behind consumer-owned ports in `@edaya/account` — zero framework lock-in and zero `auth.*` shadow tables.

#### Identity Engine Responsibilities & Hardening

| Component | Package / Schema | Responsibilities & Phase 0 Upgrades |
| --- | --- | --- |
| **Core Account & Auth Engine** | `@edaya/account` + `@edaya/adaptor-account` (`identity.*`) | • Canonical immutable `account_id` (`sub`) + multi-identifier verified contacts (`identity.identifier` with `messagingPrimary` & `recoveryEligible`)<br/>• **Native WebCrypto OTP (`adaptor-otp-crypto`):** 6-digit `crypto.getRandomValues` + HMAC-SHA256 digest + constant-time verify directly in `identity.challenge` (replaces Better Auth and removes `auth.*` schema + 3 `AsyncLocalStorage` hacks)<br/>• Opaque sessions (`identity.session`: `__Host-edaya_session` web cookies + `x-edaya-client: native` JSON renewal credentials + `securityVersion` & `requireRecent`)<br/>• TOTP MFA + recovery codes + `lastStep` replay protection + pre-session `enrollment_required` gate (`aal: strong` / `mfa_time`)<br/>• ES256 JWKS signing & rotation (`identity.jwks`, `jose`, `GET /.well-known/jwks.json`, `POST /auth/edaya/access-token` with dynamic `resource` audience)<br/>• Teacher quick-login codes (`identity.teacher_quick_code`), WhatsApp delivery receipts (`identity.otp_receipt`), escalating cooldowns, composite transactional quotas, live terms versioning, operator revocation outbox (`identity.platform_operator_command`)<br/>• **Phase 0 Scalability Fix:** Replace the global single-key Postgres advisory lock (`pg_advisory_xact_lock(hashtextextended('edaya:account-auth', 0))` in `adaptor-account/src/repository.ts`) with **sharded advisory locks keyed by normalized contact / `account_id`** so multi-region morning sign-in traffic does not serialize globally. |
| **Native OAuth 2.1 Provider** *(Phase 2)* | `@edaya/account` (`identity.oauth_*` tables) | • Focused RFC 6749/7636/8707/9700 OAuth 2.1 Authorization Code + PKCE (S256) engine reusing `@edaya/account` sessions, school/actor-profile consent UI, `jose` ES256 JWKS, and push revocation (`oauth_grant`). |

#### JWT Claim Contract (`ES256`, 5-Minute TTL)

`POST /auth/edaya/access-token` always mints a **5-minute (`exp = iat + 300`) ES256 JWT** containing:
- `sub`: EDaya's canonical `identity.account.id`
- `iss`: `https://auth.edayaplus.com`
- `aud`: validated target regional API origin (`https://api-wa-1.edayaplus.com`), restricted teacher audience (`https://api-wa-1.edayaplus.com/teacher`), or platform audience (`https://auth.edayaplus.com/platform`)
- `sid`: active session ID (for revocation matching)
- `amr`: authentication methods (e.g., `["otp_email", "totp"]` or `["teacher_code"]`)
- `auth_time` & `mfa_time` / `aal` (`standard` | `strong` — `strong` required for privileged staff when `REQUIRE_PRIVILEGED_TOTP=true` and for all `platform` operators)
- Optional `teacherScope: { schoolId, teacherId }` (teacher quick-login tokens only) or `client_id`, `grant_id`, `school_id`, `actor_kind`, `actor_id`, `scope` (OAuth 2.1 delegated tokens only)
- **Explicitly excluded:** school roles, permission lists, or mutable student/child lists.

### 3.2 Cross-Plane Token Verification & Hybrid Revocation

Regional Workers must remain resilient during transient Control Plane disruptions while still enforcing immediate forced logouts, account suspensions, and OAuth grant revocations.

```mermaid
sequenceDiagram
    participant Client
    participant CP as Control Plane (auth.edayaplus.com)
    participant Reg as Regional API (api-wa-1.edayaplus.com)

    Note over Client,Reg: Normal Request Path (Zero Per-Request Control Plane Call)
    Client->>Reg: Request + Bearer ES256 JWT (5m TTL) + X-School-Id
    Reg->>Reg: 1. Verify ES256 signature, iss, aud, exp via Edge-cached JWKS
    Reg->>Reg: 2. Check regional session_revocation_tombstones (sid / sub / grant_id)
    Reg->>Reg: 3. Resolve local profile, school status, grants & live relationships
    Reg-->>Client: 200 OK

    Note over CP,Reg: Forced Revocation Path (Instant Push)
    CP->>Reg: Service Binding RPC: pushRevocation({ type: 'session'|'account'|'oauth_grant', id, expiresAt })
    Reg->>Reg: Upsert regional revocation tombstone (TTL = max JWT TTL + clock skew = 6 min)
    Reg-->>CP: Ack

    Note over Client,Reg: High-Sensitivity Action Path (Live Confirmation)
    Client->>Reg: Sensitive mutation (ownership transfer / support grant / billing)
    Reg->>CP: Service Binding RPC: assertSessionActive(sub, sid, minAal)
    CP-->>Reg: { active: true, aal: 'strong' }
    Reg-->>Client: 200 OK
```

1. **Ordinary Requests (99%+ traffic):**
   - Validate JWT signature (`ES256`), `iss`, `aud` (must match this region's exact origin, or `${origin}/teacher` on teacher routes), `exp`, and `nbf` using edge-cached JWKS (`/.well-known/jwks.json`, cached in Worker isolate / Cache API with key-ID miss refresh).
   - Check regional `session_revocation_tombstones` (indexed by `revocation_key`, auto-purged after 6 minutes).
   - Authorize locally via `@edaya/authorization`: verify `school_id` belongs to this zone, school is not suspended, actor profile matches `sub`, and live grants/relationships authorize the canonical action.
2. **Instant Push Revocation:**
   - Whenever a user logs out, rotates credentials, revokes an OAuth grant, or a platform operator revokes a session/account, Control Plane synchronously invokes `RegionalRevocationPort.pushRevocation(...)` via Service Binding RPC to all zones listed in `control.user_school_links` for that `account_id` (falling back to Control Plane outbox retry if a zone is temporarily unreachable).
   - Tombstones expire after 6 minutes (longer than the 5-minute JWT TTL), keeping the regional table tiny and fast.
3. **High-Sensitivity Actions (Fail-Closed Live RPC):**
   - Operations carrying irreversible authority (school ownership transfer, platform support-grant redemption, S2S credential rotation, school suspension/reactivation) perform a synchronous `ControlPlaneSessionPort.assertSessionActive(sub, sid, requiredAal)` check over Service Binding RPC and fail closed if unreachable.

### 3.3 Machine Credentials & XOR Authentication Precedence

Regional APIs preserve EDaya's existing XOR bearer credential model (`apps/api/src/http/dependencies/session-actor.ts`):

1. **Human / Delegated ES256 JWT** (`auth.edayaplus.com` JWKS): interactive human (`staff`, `teacher`, `guardian`, `student`), `platform` support-grant read, or OAuth 2.1 delegated access.
2. **Staff Service Account (`sk_live_`)**: regional `service_api_keys` bound to a single school's `staff_members` (`account_kind = 'service'`).
3. **School S2S Machine Client (`s2s_live_`)**: regional `s2s_clients` strictly bound to a single `school_id`, `access_class` (`read` | `write`), and explicit `action_scopes: Permission[]` (`0080_s2s_action_scopes.sql`). `HUMAN_ONLY`, `ACCESS_CONTROL_*`, `SERVICE_ACCOUNT_*`, and `PLATFORM_*` actions are unconditionally denied.

---

## 4. Hexagonal Multi-System Academic Architecture

### 4.1 Core Principle: Boundary Ports Over One-Size-Fits-All

Education systems differ at a structural level — not merely in labels or numeric maximums:

- **Francophone West Africa (`wa-fr`):** Cohort-anchored (`6ème A`), mandatory + optional subjects inside the cohort, 0–20 continuous scale, assessment & subject coefficients, `ReportModule` groupings, *moyenne générale*, competition rank (*rang*), threshold promotion (`≥ 10/20`), *Conseil de classe* mentions.
- **Anglophone West Africa (`wa-en`):** Cohort + elective streams (`JSS1`, `SSS2 Science/Arts`), 0–100% strictly partitioned into weighted Continuous Assessment (30–40%) + Final Exam (60–70%), mapped to WAEC/BECE A1–F9 letter bands & aggregate points.
- **North America K–12 (`na-k12`):** Individual student scheduling into independent cross-grade **course sections** (`MATH-101-Sec2`), category-weighted grading (homework/tests/labs/finals), percentages / A–F / 4.0 weighted & unweighted GPA, credit accumulation (`earned / required`), **no class ranking**, cumulative multi-year high-school transcripts.
- **International / IB (`ib`):** Hybrid homeroom + multi-level SL/HL course groups, criterion-referenced rubrics (Criteria A–D scored 0–8 mapped to IB 1–7), rubric narratives, TOK/EE/CAS core points, dual-language/dual-track transcripts.

**Architectural Rule:** Do **not** force these models into one generic academic schema with sparse nullable columns or untyped JSON bags. Instead, split the school domain into:

1. **Universal School Core** (identical relational model across all schools and zones): People (`students`, `guardians`, `teachers`, `staff_members`), School Identity, `academic_years`, `academic_periods`, Finance (fees/billing/payments/allocations), Communications (announcements/conversations/notifications/family feedback), Discipline/Incidents, Private Files/R2, RBAC/Authorization, Command Journal & Outbox.
2. **System-Variant Academic Adapters** bound behind **5 explicit domain boundary ports**. When a school is provisioned, it selects an `academic_system_id` (e.g., `wa-fr`, `wa-en`, `na-k12`, `ib`) and an initial onboarding pack. Policies are snapshotted per `academic_year`, allowing a school to evolve policies across years while keeping published historical reports 100% reproducible.

### 4.2 The Five Academic Boundary Ports

Ports live with their consumers in `@edaya/core` and `@edaya/service` (preserving `tooling/repo` dependency rules); concrete implementations live in `package/academic-wa-fr`, `package/academic-wa-en`, `package/academic-na`, and `package/academic-ib`, injected into `apps/regional-api` via an `AcademicSystemRegistry` keyed by `school.academic_system_id`:

```mermaid
flowchart LR
    subgraph Core["Universal School Core (@edaya/service + @edaya/core)"]
        ATT["Session Execution & Attendance"]
        COM["Communications & Family Portal"]
        FIN["Finance & Billing"]
        DOC["Document Issuance"]
        AUTHZ["@edaya/authorization"]
    end

    subgraph Ports["Consumer-Owned Academic Boundary Ports"]
        P1["1. RosterAndPlacementPort<br/>(InstructionalGroup, resolveRoster,<br/>resolveStudentGroups, enroll/transfer)"]
        P2["2. AssessmentAndGradingPort<br/>(GradingEngine: captureEntry,<br/>computeStanding, publishOutcome)"]
        P3["3. ProgressionAndTranscriptPort<br/>(evaluateProgression, report &<br/>transcript payload builders)"]
        P4["4. CurriculumTemplatePort<br/>(system+country onboarding packs)"]
        P5["5. SchedulingPolicyPort<br/>(bell grids, N-day/A-B cycles,<br/>solver conflict layers)"]
    end

    subgraph Adapters["Runtime-Selected System Adapters"]
        A1["@edaya/academic-wa-fr<br/>Cohort + Coeff 0–20 + Rang + 1-wk Grid"]
        A2["@edaya/academic-wa-en<br/>Cohort/Stream + CA/Exam + A1–F9"]
        A3["@edaya/academic-na<br/>CourseSection + Credits/GPA + Cycles"]
        A4["@edaya/academic-ib<br/>SL/HL Groups + Criteria A–D (1–7)"]
    end

    ATT & COM & FIN & AUTHZ --> P1
    ATT --> P5
    DOC --> P2 & P3
    Core --> P4
    P1 & P2 & P3 & P4 & P5 -.->|"Selected by school.academic_system_id"| A1 & A2 & A3 & A4
```

#### Port 1: `RosterAndPlacementPort` (Enrollment & Grouping Boundary)
- **What Universal Core consumes:** A thin universal abstraction — **`InstructionalGroup`** (`id`, `school_id`, `academic_year_id`, `kind: 'cohort' | 'cohort_subject' | 'course_section' | 'advisory'`, `display_name`, `short_name`, `academic_system_id`) — plus pure query contracts:
  - `resolveRoster(groupId, asOfDate)` → active `student_id[]` (with revision token)
  - `resolveStudentGroups(studentId, academicYearId)` → groups the student participates in
  - `resolveTeacherGroups(teacherId, academicYearId)` → groups the teacher instructs/advises
- **Why this matters:** Attendance, Timetable, Announcements, Messaging, Family Feedback, Finance auto-billing, and `@edaya/authorization` (teacher/guardian record-level access) depend **only** on `InstructionalGroup` and `RosterAndPlacementPort`. They never need to know whether a student joined a math group via Francophone cohort auto-enrollment or North American credit-section registration.
- **Adapter implementations:**
  - `academic-wa-fr` & `academic-wa-en`: Backed directly by EDaya's existing `grade_levels`, `class_groups`, `subjects`, `class_subjects`, `student_class_enrollments`, and `student_subject_enrollments` (`source: 'automatic' | 'explicit'`, `scope: 'annual' | 'periods'`, tombstones, `participationRevision`). Each `ClassGroup` and `ClassSubject` maps 1:1 to an `instructional_groups` anchor row.
  - `academic-na`: Backed by `course_catalog`, `course_sections`, and `student_section_enrollments` (allowing a Grade 10 student to take Grade 11 Math independently without a single containing `ClassGroup`).
  - `academic-ib`: Backed by homeroom advisory groups + multi-level SL/HL course sections with dual-track tagging.

#### Port 2: `AssessmentAndGradingPort` (`GradingEngine`)
- **What Universal Core owns:** Evaluation lifecycle (`draft` → `submitted` → correction request → approval), publication locks, revision numbers, immutable provenance (`source_entries`, `policy_version`), and async recalculation orchestration (`grading.recalculate` outbox job).
- **What the Port delegates to each Academic System Adapter:**
  - `validatePolicy(policyConfig)` — validates system-specific year policy (e.g., continuous 0–20 scale vs. CA/Exam split weights vs. GPA scale + credit weights vs. IB criterion descriptors).
  - `validateAndNormalizeEntry(rawEntry, evaluation, policy)` — replaces the current hardcoded `kind: 'numeric'` restriction with a discriminated union (`numeric_score`, `letter_grade`, `criterion_rubric`, `pass_fail`, `absent`, `exempt`).
  - `computeSubjectStanding(entries, policy)` — calculates period/term subject outcome (e.g., coefficient-weighted mean in `wa-fr`; `CA_weight * CA_avg + Exam_weight * Exam_score` + A1–F9 band in `wa-en`; category-weighted % + GPA points in `na-k12`; criterion A–D best-fit level → 1–7 in `ib`).
  - `computePeriodOutcome(subjectStandings, policy)` — computes overall standing, module rollups (`ReportModule`), optional competition ranking (enabled in `wa-fr`/`wa-en`, explicitly suppressed in `na-k12`/`ib`), pass/credit flags, and Zod-validated `computed_summary` JSONB snapshot.

#### Port 3: `ProgressionAndTranscriptPort`
- Evaluates end-of-year promotion / retention / credit-based graduation eligibility (`evaluateProgression(studentId, academicYearId)`), replacing the current `nextGradeLevel.order > sourceGradeLevel.order`-only check when systems require threshold or credit verification.
- Maps published outcomes to system-specific document template bundles registered in `@edaya/adaptor-docs` (`report-card.wa-fr.v1`, `report-card.wa-en.v1`, `transcript.na-k12.v1`, `report-card.ib.v1`), retiring hardcoded CI translation tables (`catalog/ci-*.ts`) into the `wa-fr` adapter.

#### Port 4: `CurriculumTemplatePort`
- Replaces hardcoded `countryCode: z.enum(['CI', 'FR'])` in onboarding (`onboarding-dataset.ts`) with a registry of `(academicSystemId, countryCode, packVersion)` templates (e.g., `wa-fr:CI@1.0`, `wa-fr:SN@1.0`, `wa-en:GH@1.0`, `wa-en:NG@1.0`, `na-k12:CA-QC@1.0`, `na-k12:CA-ON@1.0`, `na-k12:US@1.0`, `ib:INTL@1.0`), while continuing to accept validated custom `datasetSnapshot` payloads.

#### Port 5: `SchedulingPolicyPort` (Timetable Grids, Rotation Cycles & Solver Conflict Layers)
- **Separates universal session execution from system-specific timetable modeling** (detailed in §4.4 below):
  - `resolveGrid(schoolId, academicYearId, instructionalGroupId)` — returns the applicable bell/period grid (single school-wide grid in `wa-fr`/`wa-en`; per-track/per-division bell schedules in `na-k12`/`ib`).
  - `mapCalendarDateToCycleSlot(date, calendarRules)` — maps concrete calendar dates to standard Mon–Sun days (`wa-fr`/`wa-en`) or N-day / Week A–B rotating cycle days (`na-k12`/`ib`, e.g., 6-day or 9-day Quebec high-school cycles).
  - `buildConflictLayers(demand, rosterPort)` — defines which occupancy layers the shared interval engine must check (`teacher + group + optional resource` for cohort schools vs. `teacher + student/block + resource` for section schools).

### 4.3 Postgres Persistence Strategy (Anchor + 1:1 Extension Tables + Versioned JSONB)

To preserve full relational integrity (foreign keys, indexes, school-scoped queries) without forcing a one-size-fits-all schema:

1. **Universal Relational Anchor Tables** (always populated for every school):
   - `academic_years`, `academic_periods`
   - `instructional_groups` (`id`, `school_id`, `academic_year_id`, `system_id`, `kind`, `name`, `short_name`, `legacy_class_group_id?`)
   - `evaluations` (`id`, `school_id`, `instructional_group_id`, `period_id`, `system_id`, `marks_status`, `marks_revision`, `evaluation_kind`, `metadata_jsonb`)
   - `evaluation_entries` (`id`, `school_id`, `evaluation_id`, `student_id`, `entry_kind`, `raw_entry_jsonb`, `designation`, `computed_jsonb`)
   - `published_outcomes` (`id`, `school_id`, `student_id`, `academic_year_id`, `period_id?`, `system_id`, `policy_version`, `status`, `publication_history_jsonb`, `source_provenance_jsonb`, `computed_summary_jsonb`)
2. **System-Specific 1:1 Extension Tables** (populated only by the active adapter):
   - *Cohort systems (`wa-fr`, `wa-en`):* Existing `grade_levels`, `class_groups`, `subjects`, `class_subjects`, `student_class_enrollments`, `student_subject_enrollments`, `report_modules` — **zero destructive rewrite required for Phase 1**.
   - *Section/Credit systems (`na-k12`):* `na_courses` (`course_code`, `credit_value`, `department`), `na_course_sections` (`instructional_group_id` PK/FK, `course_id`, `term_id`, `room_id`), `na_section_enrollments` (`student_id`, `section_id`, `credit_status`, `earned_credits`), `na_gpa_policies`.
   - *IB systems (`ib`):* `ib_programme_tracks` (`MYP` | `DP`), `ib_subject_groups`, `ib_rubric_criteria` (`criterion_code` A–D, `max_level: 8`), `ib_core_records` (TOK/EE/CAS).
3. **Strict JSONB Rule:** JSONB columns are used **exclusively** for immutable versioned policy snapshots, discriminated raw entry payloads, and immutable computed output snapshots — always validated at read/write boundaries by versioned Zod schemas owned by the corresponding adapter. Relational foreign keys and enrollment constraints stay strictly normalized in SQL.
4. **Migration Path for Operational Tables:** In Phase 1, `schedules`, `lesson_sessions`, `attendance_sheets`, and `assessments` retain `class_group_id` and gain an indexed `instructional_group_id` backfilled 1:1 from `class_groups` / `class_subjects`. By Phase 3, `class_group_id` becomes nullable for non-cohort systems while remaining enforced by the cohort adapter.

### 4.4 Timetable & Sessions Management: What Is Universal vs. System-Specific

A detailed audit of `edaya_backend`'s scheduling subsystem (`schema/scheduling.ts`, `capabilities/timetable/`, `capabilities/attendance/`) shows a clean split between **universal session execution** and **system-variant timetable rules**:

- **Universal Across All School Systems (Shared Core — ~90% of Session Management):**
  - **Concrete `LessonSession` occurrences:** UTC intervals (`startsAt`, `endsAt`, `calendarDate`), lifecycle (`pending` / `completed` / `cancelled`), `isException`, snapshotted `timetableTeacherIds`, `sessionNote`, and regeneration protection (`regeneration-protection.ts`).
  - **Session attendance & logbook workflow:** Taking per-session roll (`lesson:<lessonSessionId>`) using `RosterAndPlacementPort.resolveRoster(instructionalGroupId, startsAt)`, recording logbook notes/progress, and running teacher corrections/approvals.
  - **Shared primitives:** `teacher_unavailabilities`, `resources` (`location`/`equipment`), student/teacher read views (`getStudentTimetable`, `getGuardianOccurrenceDetail`), and the `TimetableOccupancyIndex` interval-overlap engine (generalized from `'teacher' | 'class_group'` to `'teacher' | 'group' | 'student' | 'resource'`).
- **System-Specific Behind `SchedulingPolicyPort` (4 Real Divergences in Today's Code):**
  1. **Session anchor:** Today `schedules`, `lesson_sessions`, `attendance_sheets`, and `class_subject_progress` hard-require `classGroupId NOT NULL` + `classSubjectId NOT NULL`. Re-anchoring on `instructional_group_id` lets cohort sessions point to `(ClassGroup, ClassSubject)` while `na-k12`/`ib` sessions point to a cross-grade `CourseSection`.
  2. **Bell grids & rotating cycles:** Today `period_definitions` enforces one school-wide 1-week grid and `resolver.ts` hardcodes a Mon–Fri 5-day workload loop (`offset < 5`). `SchedulingPolicyPort` lets `wa-fr`/`wa-en` keep a 1-week grid (removing the hardcoded 5-day bug) while `na-k12`/`ib` add multi-bell grids (Primary vs. Secondary) and rotating N-day / Week A–B calendar cycle mappers.
  3. **Conflict checking & auto-generation:** Today `TimetableOccupancyIndex` checks only `teacher` and `class_group` (no rooms, no individual students). Cohort adapters check `teacher + group + optional resource`; section adapters check `teacher + student/block-band + resource`.
  4. **Attendance mode:** Cohort primary/middle schools use `daily` homeroom roll (`daily:<classGroupId>:<date>`) or `session` roll; `na-k12`/`ib` high schools default to per-section `session` roll plus optional advisory homeroom roll.

### 4.5 Gradual Academic System Rollout & Cross-Repo Impact Matrix

Academic systems are **not** built all at once. Extraction begins strictly with the current Francophone system (`wa-fr`), exposing a school-level **`academicCapabilities`** descriptor on bootstrap (e.g., `groupingMode: 'cohort' | 'section' | 'hybrid'`, `gradingModel`, `supportsRank`, `supportsAssessmentCategories`, `attendanceModes`, `scheduleCycleKind`) so frontend and mobile evolve incrementally with zero big-bang rewrites:

| Rollout Stage | `edaya_backend` Impact | `edaya_frontend` (`webapp` & `webadmin`) Impact | `edaya_mobile` (`guardian` & `teacher`) Impact |
| --- | --- | --- | --- |
| **Stage 1: Extract `wa-fr` (Phase 1)**<br/>*Zero breaking changes* | Keep existing Francophone tables untouched; add `schools.academic_system_id` (default `'wa-fr'`) + `instructional_groups` 1:1 backfill; extract existing grading/progression/CI templates/weekly solver into `package/academic-wa-fr` behind the 5 ports; return `academicCapabilities` in bootstrap; fix `resolver.ts` Mon–Fri loop & add optional `resource` conflict layer; **begin replacing raw-SQL `/20` averages (`student-directory.ts`, `student-history.ts`) with precomputed standings materialized by `AssessmentAndGradingPort`**. | **Minimal:** Consume `academicCapabilities` on bootstrap (zero UX regression); upgrade onboarding country/system picker; display `academicSystemId` + `zoneId` in `webadmin`. | **Zero breaking changes** for academic views (only multi-origin bootstrap & offline outbox origin migration in §2.3). |
| **Stage 2: Add `wa-en` (Phase 2)**<br/>*Cohort + CA/Exam + A1–F9* | Reuse cohort `RosterAndPlacementPort` and weekly `SchedulingPolicyPort`; add `package/academic-wa-en` (CA 30–40% + Exam 60–70% category weights, A1–F9 bands, GH/NG onboarding packs) + `report-card.wa-en.v1` in `adaptor-docs`; **complete removal of hardcoded raw-SQL `/20` averages and French-only `collate edaya_directory_fr` assumptions** in directory/history queries. | **Capability-gated UI variants only** in Grading Policy config, Evaluation category selector (`CA` / `Exam`), and Report Card view (CA/Exam/Band columns). People, Finance, Attendance, Timetable, Announcements, and Messaging remain 100% unchanged. | `apps/teacher`: show assessment category (`CA` / `Exam`) when enabled by `academicCapabilities`.<br/>`apps/guardian`: render structured report sections/bands dynamically (no hardcoded `/20`). |
| **Stage 3: Add `na-k12` & `ib` (Phase 3)**<br/>*Sections, GPA/Credits, Rubrics, Cycles* | Add `package/academic-na` & `package/academic-ib` + 1:1 extension tables (`na_courses`, `na_course_sections`, `na_section_enrollments`, `ib_rubric_criteria`); relax `class_group_id` to nullable on operational tables (anchored on `instructional_group_id`); add multi-bell grids, N-day/A–B cycle mappers, and student/block occupancy layers; **upgrade SQL authorization compiler (`resource-access-scope.ts`), Finance auto-billing (`auto-billing-store.ts`), and 9 raw-SQL projection stores** to resolve student/group membership via `instructional_groups` + `RosterAndPlacementPort` so cohort-less students are fully visible and billable. | Route/navigation adapts to `groupingMode` (`Classes` vs. `Courses & Sections`); add **Student Timetable** tab on `/school/students/[id]`; add IB criterion rubric entry matrix; hide class-rank UI when `!supportsRank`. | `apps/teacher`: generalize `TeacherWorkspaceSelection` from `(classGroupId, classSubjectId)` to `instructionalGroupId`; extend Drift `TeacherOutboxRows` for section/rubric entries.<br/>`apps/guardian`: already student-anchored for timetable & session detail; decouple `StudentContextController` and `SubjectLogbookController` from assuming a single `classGroupId` per student. |

---

## 5. Cross-Plane S2S Communication & Platform Administration

### 5.1 Hexagonal Ports & Cloudflare Service Bindings (RPC)

All cross-plane communication uses **consumer-owned TypeScript port interfaces** (never a shared central `packages/ports`) implemented by three interchangeable transport adapters:

1. **Production / Staging (`adaptor-cf-rpc`):** Named `WorkerEntrypoint` classes over **Cloudflare Service Bindings**. Provides typed native RPC over Cloudflare's internal backbone with zero public internet exposure, zero TLS/cold-start overhead, and identical behavior in local multi-worker `wrangler dev` — eliminating the need for gRPC.
2. **Local Bun Dev (`adaptor-local-rpc`):** Lightweight authenticated HTTP or in-process bridge between local Control Plane and Regional servers.
3. **Unit / Integration Tests (`adaptor-in-memory-rpc`):** Synchronous `InMemoryAdapter` implementing the exact same port interfaces with contract tests shared across all three transports.

#### Complete Cross-Plane RPC Contracts (Closing All 14 Live DB Crossings)

| Port (Consumer-Owned) | Caller → Callee | Key Operations & Invariants |
| --- | --- | --- |
| `RegionalProvisioningPort` | Control Plane → Regional Zone | `provisionSchool(requestId, schoolId, ownerAccountId, academicSystemId, config)`, `decommissionSchool(requestId, schoolId)` |
| `RegionalAdminCommandPort` | Control Plane → Regional Zone | `setSchoolStatus(requestId, schoolId, status, reason)`, `transferSchoolOwner(requestId, schoolId, newOwnerAccountId)`, `issueSupportGrant(...)`, `revokeSupportGrant(...)`, `retryFailedSchoolJob(...)` |
| `RegionalRevocationPort` | Control Plane → Regional Zone | `pushRevocation({ type: 'session' \| 'account' \| 'oauth_grant', id, expiresAt })` |
| `RegionalInvitationClaimPort` | Control Plane → Regional Zone | `lookupInvitationClaim(tokenHash)`, `commitInvitationClaim(requestId, tokenHash, accountId)` — replaces today's nested cross-DB transaction in `/public/invitation-claims/{verify,complete}` with an idempotent 2-phase saga (Control Plane terminates HTTP for `__Host-edaya_session`, routes via `zoneId` embedded in sealed invite tokens or Control Plane index). |
| `RegionalTeacherCodePort` | Control Plane → Regional Zone | `verifyTeacherCodeEligibility(schoolId, teacherId, accountId)` |
| `RegionalMessagingWebhookPort` | Control Plane → Regional Zone | `recordSchoolPhoneReceipt(schoolId, payload)` (routed via `school:<zoneId>:<id>` opaque callback prefix from Meta's single WABA webhook on Control Plane), `syncWhatsAppTemplateStatus(payload)` (broadcast to all zones). |
| `RegionalNotificationLocalePort` | Control Plane → Regional Zone | `syncAccountNotificationLocale(accountId, locale, version)` (fanned out to all zones in `user_school_links` with outbox retry). |
| `ControlPlaneRegistryPort` | Regional Zone → Control Plane | `upsertUserSchoolLink(accountId, schoolId, actorKinds, requiresPrivilegedTotp, linkVersion)`, `removeUserSchoolLink(...)`, `reportSchoolSummary(schoolId, status, counts)`, `reportDailyUsage(schoolId, date, metrics)` — **Note:** projecting `requiresPrivilegedTotp` onto `control.user_school_links` lets Control Plane enforce mandatory TOTP on login with **zero** cross-region fan-out! |
| `ControlPlaneSessionPort` | Regional Zone → Control Plane | `assertSessionActive(accountId, sessionId, requiredAal)` (sensitive actions only), `resolveAccountContacts(accountIds[])` (batch contact lookup for regional notification dispatch, backed by regional cache updated on contact change), `canSignInWithContact(channel, value)`. |
| `ControlPlaneQuickCodePort` | Regional Zone → Control Plane | `getActiveTeacherQuickCode(schoolId, teacherId)`, `issueTeacherQuickCode(requestId, schoolId, teacherId, accountId, expiresAt)` (replaces direct `identity.teacher_quick_code` writes in `teacher-quick-code.routes.ts`). |
| `ControlPlaneMessagingVerificationPort` | Regional Zone → Control Plane | `sendContactVerificationCode(requestId, channel, destination, code)` (replaces direct `identityRuntime.sendContactCode` in `/core/me/messaging/verify`). |

### 5.2 School Provisioning Saga & Zone Cutover Invariant

#### Provisioning Flow (Zero Distributed Transactions)
1. **Reserve Globally (Control Plane):** Validate eligibility (`ALLOW_PUBLIC_SCHOOL_REGISTRATION` or platform `creation_invitation`), allocate immutable `school_id`, assign `zone_id` + `academic_system_id`, insert `control.tenants` with `status = 'provisioning'`, write idempotent `platform_command_receipt`.
2. **Provision Regionally (Service Binding RPC):** Call `RegionalProvisioningPort.provisionSchool(requestId, ...)` on the target zone. The region transactionally creates `schools`, owner `staff_members`, initial academic system bindings, and default notification config — returning a durable receipt.
3. **Activate Globally (Control Plane):** Mark `control.tenants.status = 'active'` and insert the owner's `control.user_school_links` row.
4. **Reconciliation:** If step 2 or 3 fails mid-flight, a Control Plane reconciliation job replays step 2 with the same `requestId` (idempotent) or transitions expired unfinished reservations to `failed` and invokes cleanup.

#### School Zone-Move Cutover Rule
Moving an existing school between zones (e.g., `wa-1` → `eu-1` or `na-1`):
1. Put `control.tenants` in `migrating` (pausing regional writes, cron dispatches, and queue execution for that `school_id`).
2. Drain or fence all in-flight `command_outbox` and `notify.jobs` rows for the school.
3. Copy and checksum-verify all school-scoped PostgreSQL rows and R2 objects into the target zone; reconcile any presigned URL or pending webhook references.
4. Atomically update `control.tenants.zone_id` + `region_api_url` and bump `link_version` in `user_school_links`.
5. Resume writes exclusively on the target zone and mark the source zone's school rows read-only/archived. **Never allow two zones to accept writes for the same `school_id`.**

### 5.3 Platform Administration (`apps/webadmin`) Across Regions

Today, `platform_users`, `administration_records`, `organizations`, `support-cases/grants`, `platform_command_outbox`, and `platform_usage_daily` live inside the School DB. After the split:

- **Global Control Plane owns:** `platform_users`, global platform settings, `organizations`, `tenants` registry, `creation_invitations`, SaaS subscription billing, global audit log, and an **eventually-consistent summary projection** of schools (status, zone, academic system, student/staff counts, daily usage rollups updated via `ControlPlaneRegistryPort` outbox events from regions).
- **Regional Planes own:** Authoritative school state, school-level `support_grants` & owner consent records, per-school `s2s_clients`, regional `notify.*` delivery logs, and regional audit trails.
- **`apps/webadmin` Traffic Model:**
  - Talks to `auth.edayaplus.com` (`aud: platform`, `X-Actor-Kind: platform`, TOTP `aal: strong` mandatory) for all global views (tenant directory, organizations, creation invitations, usage dashboards, billing) and authoritative mutations (which Control Plane dispatches to the owning region via `RegionalAdminCommandPort` with durable receipts).
  - For **masked support-grant reads** (inspecting a specific school's notification delivery failures or masked operational records under an active owner-consented support case), `webadmin` requests a short-lived support-scoped JWT (`aud: region_api_url`, `supportGrantId`) from Control Plane and connects **directly** to the owning `region_api_url`. Student PII never transits Control Plane.

---

## 6. Asynchronous Processing, Queues, Messaging & Realtime

### 6.1 Plane-Owned Queues & Outbox Architecture

EDaya already runs a production-grade transactional outbox (`command_outbox` / `platform_command_outbox` with `FOR UPDATE SKIP LOCKED`, leases, exponential backoff, max 8 attempts, `dead` terminal state) paired with a Cloudflare D1 scheduler (`SCHEDULER_DB`) and Cloudflare Cron (`*/5 * * * *`). We **preserve this exact durability model** and split the single `CRON_JOBS` queue into workload-isolated queues per plane with dedicated Dead Letter Queues:

| Plane | Queues (each paired with `-dlq`) | Workload Profile & SLA |
| --- | --- | --- |
| **Control Plane** | `edaya-ctrl-auth-ops`<br/>`edaya-ctrl-provisioning`<br/>`edaya-ctrl-billing` | Auth maintenance, revocation retries, school provisioning/reconciliation sagas, SaaS billing webhooks & invoices. |
| **Regional Plane (`<zone>`)** | `edaya-<zone>-notifications`<br/>`edaya-<zone>-documents`<br/>`edaya-<zone>-webhooks`<br/>`edaya-<zone>-cron` | • `notifications`: Low-latency Email, FCM, WhatsApp, SMS (`adaptor-notify`).<br/>• `documents`: Bursty, CPU/browser-heavy batch PDF report cards & transcripts (`adaptor-docs` + `BROWSER` + R2).<br/>• `webhooks`: Outbound HMAC-signed partner event delivery with bounded retries.<br/>• `cron`: Periodic regional maintenance, grading recalculations (`grading.recalculate`), auto-billing (`finance.auto-billing`), durable imports (`school-import.execute`), private file cleanup. |

- **Idempotency & Revision Fencing:** Every queue message carries a deterministic `jobId` + `resourceRevision` (never bulky PII payloads). Consumers claim work from Postgres (`command_outbox` / `notify.jobs`), verify the current revision before side effects, and reconcile ambiguous external provider responses.
- **Worker Extraction Trigger:** Start with `fetch()`, `scheduled()`, and `queue()` exported from the single `apps/regional-api` Worker per zone (matching today's `apps/api/src/entries/worker.ts`). Extract `queue()` into a dedicated `apps/regional-jobs` Worker inside the same Terragrunt regional module once observed metrics exceed thresholds (e.g., `documents` queue age > 60s, report-card P95 > 10s, or Hyperdrive pool saturation during end-of-term runs). Reserve **Cloudflare Workflows** for future durable multi-step term-close orchestrations (lock grades → batch render PDFs → dispatch guardian notifications).

### 6.2 Messaging, Documents & Client Sync (Retained In-House Stack)

- **Messaging (`@edaya/adaptor-notify`):** Retained in-process per region — **no Knock or Novu**. Channels remain Cloudflare Email (`EMAIL` binding), direct FCM HTTP v1 (`adaptor-fcm`), direct Meta WhatsApp Graph API (`adaptor-whatsapp`), and prefix-routed Africa's Talking SMS (`adaptor-sms`). Inbound Meta/WhatsApp webhooks route via a thin Control Plane dispatcher (or per-zone webhook URL) to the owning zone based on phone-number/message metadata.
- **Documents (`@edaya/adaptor-docs`):** Precompiled Handlebars + AJV + `pdf-lib` signature overlays rendered via regional Cloudflare Browser Rendering (`BROWSER`) or Gotenberg, stored in regional R2 with presigned URLs.
- **Realtime & Offline Sync:** **No PartyKit, WebSockets, or Durable Objects.** Retain visibility-aware HTTP polling (web: 15s–60s backoff; mobile: 15s foreground polling) + FCM foreground refresh triggers + Teacher Mobile Drift SQLite offline outbox (`TeacherOutboxRows`, scoped by `origin`).

---

## 7. Open Platform, OAuth 2.1, Webhooks & EDaya Spark Migration

### 7.1 Native OAuth 2.1 Provider (Built on `@edaya/account` + `jose`)

Implemented natively on `apps/control-plane` (`identity.oauth_clients`, `identity.oauth_authorization_codes`, `identity.oauth_grants`), reusing `@edaya/account`'s existing sessions, consent UI, ES256 JWKS signing keys, and push-revocation pipeline without third-party auth-framework bridging:

- **Grant Flow:** Authorization Code + **PKCE (S256)** mandatory; confidential client authentication for server-side partners; strict pre-registered redirect URIs.
- **Consent & Binding:** During consent on `auth.edayaplus.com`, the user selects the target **school** (and **actor profile** when holding multiple profiles) from their discovered schools. The resulting grant is bound to `(client_id, account_id, school_id, actor_kind, actor_id, zone_id, scopes[])`.
- **Standardized Public Scopes** (mapped to EDaya's canonical `@edaya/authorization` actions):
  - `profile:read` — basic user & school identity
  - `directory:read` — visible classes/groups & linked students
  - `courses:read` — instructional groups, subjects, syllabus chapters, timetable
  - `grades:read` — released assessments, marks, and published report cards
  - `assignments:read` — coursework, homework, and deadlines
  - `attendance:read` — attendance summaries for authorized students
- **Audience-Pinned Regional Access Tokens:** Control Plane issues 5-minute ES256 JWTs pinned to `aud = target_region_api_url` carrying `sub = account_id`, `client_id`, `grant_id`, `school_id`, `actor_kind`, `actor_id`, and `scope`.
- **Regional Intersection Enforcement:** Regional Hono middleware enforces:

$$\text{Effective Access} = (\text{Live Regional Profile Role \& Relationships}) \cap (\text{OAuth Grant Scopes \& School/Actor Binding}) \cap (\text{Release / Visibility Policy})$$

  - *Example:* A guardian authorizing EDaya Spark with `grades:read` can **only** retrieve published/released marks for children **currently linked** to that guardian in that school. Draft marks remain invisible; if the school revokes the guardian-student link or suspends the school, regional access stops immediately even before token expiry.
  - Revoking a consent grant on Control Plane triggers `RegionalRevocationPort.pushRevocation({ type: 'oauth_grant', id: grantId })` to the owning region.

### 7.2 Generic Regional Outbound Webhooks

Regional APIs emit standardized, tenant/partner-agnostic domain events from the regional transactional outbox (`command_outbox` → `edaya-<zone>-webhooks` queue) **strictly after transaction commit and visibility release**:

- **Initial Event Catalog:** `score.published`, `report_card.published`, `assignment.created`, `assignment.updated`, `attendance.recorded`, `enrollment.changed`, `guardian_link.changed`.
- **Minimal Reference Payloads (Zero PII Leakage in Transit):**
  ```json
  {
    "eventId": "evt_01J...",
    "eventType": "score.published",
    "eventVersion": 1,
    "occurredAt": "2026-12-05T18:00:00Z",
    "schoolId": "sch_01J...",
    "zoneId": "wa-1",
    "resource": { "type": "assessment", "id": "asmt_01J...", "revision": 3 }
  }
  ```
  Partners fetch authorized record details using their scoped OAuth 2.1 or S2S token against `region_api_url`.
- **Security & Reliability Controls:**
  - Regional tables: `webhook_subscriptions` (`school_id`, `client_id`, `target_url`, `event_types[]`, `signing_secret_encrypted`, `previous_secret_encrypted`, `secret_rotation_ends_at`, `status`) and `webhook_deliveries` (`event_id`, `subscription_id`, `attempt`, `http_status`, `next_retry_at`, `dead_at`).
  - **SSRF Protection:** Enforce HTTPS-only public destinations; block private/loopback/link-local/metadata IP ranges at registration and DNS-resolution time.
  - **HMAC-SHA256 Signing:** `X-Edaya-Event-Id`, `X-Edaya-Timestamp`, and `X-Edaya-Signature: v1=<hmac(secret, "${timestamp}.${rawBody}")>` (dual-signature support during secret rotation).
  - **Delivery Policy:** Bounded exponential backoff retries → `edaya-<zone>-webhooks-dlq`; re-verify subscription + client grant eligibility before every attempt or operator replay.

### 7.3 Incremental Migration of EDaya Spark

EDaya must never hardcode awareness of Spark inside core domain logic, while safely transitioning existing Spark integrations without breaking live flows:

1. **Immediate Hardening (Phase 0/1):** Audit Spark's actual API calls against `package/domain-core/src/domain/platform/s2s-legacy-scopes.ts` (which currently over-grants payments and student notes) and narrow its `s2s_clients.action_scopes` to least privilege. Keep `apps/webadmin` Spark policy/key rotation controls gated until the Spark repository passes end-to-end qualification checks.
2. **Dual-Track Cutover (Phase 2):**
   - Register Spark as the **first OAuth 2.1 partner client** on Control Plane (`auth.edayaplus.com`).
   - Move user-facing student/guardian workflows and guardian child discovery off `POST /internal/edaya-spark/resolve-guardian` onto OAuth 2.1 + standard regional APIs (`GET /core/authorization/profiles`, `courses:read`, `grades:read`).
   - Subscribe Spark to regional webhooks (`score.published`, `assignment.created`) via `webhook_subscriptions`.
   - Retain narrowed school-approved `s2s_live_` machine credentials strictly for approved unattended background operations.
3. **Qualification & Decommission:** Validate consent withdrawal, lost guardian links, school suspension, draft-grade invisibility, and webhook deduplication/replay using a reference OAuth test client first, then qualify Spark end-to-end before retiring `POST /internal/edaya-spark/resolve-guardian` and automatic `edaya-spark-onboarding.ts` provisioning.

---

## 8. Monorepo & Infrastructure-as-Code Layout

### 8.1 Monorepo Structure (Preserving Consumer-Owned Ports)

`edaya_backend` keeps its existing strict hexagonal layout (`apps/*`, `package/*`, `tooling/*`) and `tooling/repo/lib/dependency-graph.ts` enforcement (`0` exceptions; ports remain owned by their consumers):

```text
edaya_backend/
├── apps/
│   ├── control-plane/             # Global Control Plane Worker (auth.edayaplus.com)
│   │   └── src/
│   │       ├── entries/           # worker.ts (fetch, scheduled, queue, RPC Entrypoints), local.ts
│   │       ├── identity/          # @edaya/account HTTP routes, WebCrypto OTP, JWKS, Native OAuth 2.1, teacher-code, WhatsApp router
│   │       ├── discovery/         # tenants registry, user_school_links, discovery API
│   │       ├── administration/    # platform_users, orgs, invitations, summaries, RPC dispatch
│   │       └── billing/           # SaaS subscription & billing module
│   ├── regional-api/              # Identical Regional School API Worker (api-<zone>.edayaplus.com)
│   │   └── src/
│   │       ├── entries/           # worker.ts (fetch, scheduled, queue, RPC Entrypoints), local.ts
│   │       ├── auth/              # Edge JWKS verifier, revocation tombstones, OAuth scope intersection
│   │       ├── rpc/               # RegionalProvisioningEntrypoint, RegionalAdminEntrypoint, RevocationEntrypoint, InvitationClaimEntrypoint
│   │       └── runtime/           # AcademicSystemRegistry wiring (wa-fr, wa-en, na-k12, ib)
│   ├── edge-compat-proxy/         # Transitional facade for api.edayaplus.com (retired post-cutover)
│   └── api/                       # Retired once control-plane + regional-api cutover completes
├── package/
│   ├── domain-account/            # (@edaya/account) First-party identity core, OTP/TOTP/JWT/OAuth 2.1 domain & ports
│   ├── domain-core/               # (@edaya/core) Universal entities + 5 Academic Boundary Ports + platform ports
│   ├── domain-authorization/      # (@edaya/authorization) Local RBAC, relationships, S2S & OAuth scope intersection
│   ├── domain-service/            # (@edaya/service) Use-cases, workflows, command journal, webhook outbox
│   ├── domain-control-plane/      # (@edaya/control-plane) Tenant registry, discovery, global admin, billing, RPC ports
│   ├── academic-wa-fr/            # (@edaya/academic-wa-fr) Francophone WA adapter (0–20, coeff, rang, CI/SN packs)
│   ├── academic-wa-en/            # (@edaya/academic-wa-en) Anglophone WA adapter (CA+Exam, A1–F9, GH/NG packs)
│   ├── academic-na/               # (@edaya/academic-na) NA K–12 adapter (CourseSection, credits, 4.0 GPA, transcripts)
│   ├── academic-ib/               # (@edaya/academic-ib) International/IB adapter (SL/HL, Criteria A–D, 1–7)
│   ├── notification-templates/    # (@edaya/notification-templates)
│   ├── api-client/                # Split ControlPlaneClient & RegionalSchoolClient OpenAPI packages/entrypoints
│   └── adaptor-*/                 # adaptor-postgres, adaptor-account, adaptor-otp-crypto,
│                                  # adaptor-cf-rpc, adaptor-notify, adaptor-cloudflare-email, adaptor-fcm,
│                                  # adaptor-whatsapp, adaptor-sms, adaptor-r2, adaptor-docs, adaptor-webhooks
│                                  # (adaptor-auth and adaptor-auth-better-auth RETIRED & REMOVED)
└── infra/                         # Terragrunt / Terraform IaC
    ├── root.hcl                   # Remote state, Cloudflare & DB provider configs
    ├── global/                    # Control Plane stack (auth.edayaplus.com, Control PG+Hyperdrive, D1, Queues)
    ├── modules/
    │   └── regional-plane/        # Reusable module: Regional Worker, PG+Hyperdrive, R2, D1, 4 Queues+DLQs,
    │                              # Browser Rendering, Service Bindings, api-<zone>.edayaplus.com DNS
    └── zones/
        ├── staging-wa-1/
        ├── prod-wa-1/             # West Africa zone (starting with Côte d'Ivoire)
        ├── prod-na-1/             # North America zone (PIPEDA/FERPA residency)
        └── prod-eu-1/             # Europe zone (GDPR residency, optional)
```

- **`edaya_frontend`:** Keeps `apps/webapp`, `apps/webadmin`, and `packages/web-auth` (upgraded to `PUBLIC_AUTH_URL`, dynamic `getRegionalClient(regionApiUrl)`, and dual OpenAPI client bindings).
- **`edaya_mobile`:** Keeps `apps/guardian`, `apps/teacher`, `packages/edaya_auth`, `packages/edaya_shared`, and `packages/edaya_api_client` (upgraded to `AUTH_URL` bootstrap, parameterized `createEdayaSchoolClient(baseUrl)`, multi-zone FCM registration, and Drift/SharedPreferences origin migration).

### 8.2 Tooling, OpenAPI Codegen & Worker Bundle Hygiene (Mandatory Phase 0 Work)

Splitting `apps/api` into `apps/control-plane` + `apps/regional-api` directly touches repo infrastructure that currently assumes a single Worker and a single OpenAPI spec:

1. **Dual OpenAPI Codegen (TS & Dart):**
   - Today both `edaya_backend/tooling/repo/codegen/src/extract/bindings.ts` and `edaya_mobile/packages/edaya_api_client/tool/generate_api_bindings.dart` throw fatal errors when a spec has zero `x-edaya-kind` entity operations (true for `control-plane`) and omit `auth` contracts on a regional-only spec. Moreover, existing `authorization` and `platformUsers` namespaces mix Control Plane and Regional routes.
   - **Upgrade:** Export two distinct OpenAPI specs (`openapi.control.json` and `openapi.regional.json`), cleanly separate Control vs. Regional route namespaces, and update both TS and Dart generators + `edaya_frontend/tooling/repo/ops/client.ts` to emit independent `ControlPlaneClient` and `RegionalSchoolClient` bindings with dual schema fingerprints.
2. **Generalizing `tooling/repo` (41 Files):**
   - Update `dependency-graph.ts` (`ALLOWED_INTERNAL_DEPENDENCIES`, `TYPE_ONLY_FOR_ADAPTORS`), `boundaries.ts`, `layout-identity.ts`, `eslint.config.js`, `ci/typecheck.ts`, `runtime-boundaries.ts`, `worker-parity.ts`, and `ops/release.ts` to support multiple Worker apps (`apps/control-plane`, `apps/regional-api`, `apps/edge-compat-proxy`) with per-Worker binding manifests (e.g., Control Plane has `HYPERDRIVE_CONTROL` + `EMAIL`, no `BROWSER`; Regional API has `HYPERDRIVE_SCHOOL` + `BROWSER` + R2, no `HYPERDRIVE_AUTH`).
3. **Worker Bundle Budget (`14 MB` Uncompressed Baseline):**
   - Keep `adaptor-docs`, `pglite`, Handlebars templates, and heavy academic adapters strictly out of `apps/control-plane`, and enforce automated bundle-size + startup-CPU checks per Worker in CI (staying comfortably below Cloudflare Workers' 10 MB compressed ceiling).

### 8.3 Infrastructure-as-Code & Provider-Agnostic Postgres Strategy

- **Provider-Agnostic PostgreSQL via Cloudflare Hyperdrive:** All Workers connect via Hyperdrive bindings (`HYPERDRIVE_CONTROL`, `HYPERDRIVE_SCHOOL`) using standard Drizzle PostgreSQL drivers. **Neon** is the default managed Postgres provider in Terragrunt modules (with region-pinned projects per zone), while remaining swappable to RDS, Cloud SQL, or local Postgres in any zone module without touching application code.
- **Wrangler → Terragrunt Migration Discipline:**
  1. Treat current `apps/api/wrangler.jsonc` and `config.{staging,production}.jsonc` as the authoritative inventory.
  2. Assign **one single deployment owner** per resource (Terraform owns infrastructure bindings, queues, D1, R2, Hyperdrive, DNS, Service Bindings; Wrangler/CI deploys Worker code bundles referencing Terraform-managed bindings).
  3. Run `terraform import` on all existing staging and production resources (Hyperdrive configs, R2 buckets, D1 databases, queues, DNS records) and confirm zero-diff `plan` before applying changes. Never destroy/recreate stateful stores or overwrite secrets.

### 8.4 Data Residency & Compliance Evidence

Naming a zone `na-1` or `eu-1` does **not** automatically confer legal residency compliance. Before launching any residency-bound zone, document and verify:

1. **PostgreSQL & Backups:** Confirm primary database, read replicas, WAL archives, and automated snapshots reside exclusively in the approved jurisdiction (e.g., Canada Central / US East for `na-1`).
2. **Cloudflare R2 Jurisdiction:** Use **R2 Jurisdiction Restrictions** (not mere location hints) where legally required so objects cannot replicate outside the jurisdiction.
3. **Hyperdrive, Worker Execution, Logs & D1:** Document Cloudflare edge processing, Smart Placement, log retention/PII scrubbing, and D1 scheduler placement (storing opaque IDs only — zero student PII in D1 or queue payloads).
4. **Global Account Disclosure:** Explicitly document in customer DPAs/privacy policies that minimal identity records (`account_id`, verified login email/phone, `user_school_links` IDs) reside on the Global Control Plane, while all educational records (grades, attendance, notes, health, finance, files) stay strictly inside the assigned Regional Plane. Obtain jurisdiction-specific legal review before making contractual PIPEDA, FERPA, or GDPR commitments.

---

## 9. Phased Implementation Roadmap, Pre-Flight Gates & Exit Criteria

### Pre-Flight Gate (Before Starting Phase 0)
- **Land & Qualify In-Flight `feature/admin-webapp` Backlog:** Resolve dirty working trees, qualify and deploy pending migrations (`0078`–`0080`, Account `0008`) to staging, and clear the Phase 3/4 mobile adoption gate (`docs/archive/proposals/client-alignment-plan.md`) so the multi-region split starts from a clean, deployed baseline.
- **Note on `edaya_spark` Repository:** Absence of the `edaya_spark` repo blocks Spark's actual Phase 2 cutover and `webadmin` Spark policy enablement, but does **not** block Phase 0, Phase 1, or qualifying the Phase 2 Open Platform with a reference OAuth/webhook client.

### Phase 0 — Baseline Hardening, Retiring Better Auth & Multi-Worker Tooling
- **Goals:** Remove Better Auth, eliminate global auth bottlenecks, and make repo tooling + OpenAPI codegen multi-Worker ready without changing production topology yet.
- **Key Deliverables:**
  1. **Drop Better Auth:** Replace `adaptor-auth-better-auth` with native WebCrypto HMAC OTP (`adaptor-otp-crypto`) storing challenges directly in `identity.challenge`; remove `better-auth`, `package/adaptor-auth`, `package/adaptor-auth-better-auth`, and drop legacy `auth.*` tables.
  2. **Shard Auth Advisory Lock:** Replace the global `pg_advisory_xact_lock('edaya:account-auth')` in `adaptor-account/src/repository.ts` with per-contact / per-`account_id` advisory locks.
  3. **CORS & Origin Policy Fixes:** Set `credentials: false` and strict origin rejection on School API CORS; align `identity/request-policy.ts` with local multi-port dev (`localhost`-only).
  4. **Isolate Platform Admin & Academic Anchors:** Put `platform_users`, global settings, `organizations`, `creation_invitations`, and `platform_command_outbox` behind `ControlPlaneAdminStore`; add `instructional_groups` anchor table + backfill from `class_groups` / `class_subjects`; audit and narrow `s2s-legacy-scopes.ts`.
  5. **Split OpenAPI Codegen & Generalize `tooling/repo`:** Upgrade TS & Dart OpenAPI generators for dual specs (`ControlPlaneClient` + `RegionalSchoolClient`), generalize the 41 `tooling/repo` single-Worker checks (`runtime-boundaries.ts`, `worker-parity.ts`, `layout-identity.ts`, `release.ts`), and bootstrap `infra/` Terragrunt importing existing staging Wrangler resources with zero-diff plans.
- **Exit Criteria:** All unit, Postgres integration, and browser tests pass with Better Auth completely removed; zero cross-boundary SQL joins between Identity/Control and School tables; dual TS & Dart OpenAPI clients build cleanly; zero-diff `terragrunt plan` on staging.

### Phase 1 — Global Control Plane + First Regional Zone (`wa-1`) + `academic-wa-fr`
- **Goals:** Split runtime ownership into `auth.edayaplus.com` + `api-wa-1.edayaplus.com`, safely migrate web & mobile clients (preserving offline teacher drafts), and isolate Francophone WA behind the 5 academic boundary ports.
- **Key Deliverables:**
  1. Deploy `apps/control-plane` (`auth.edayaplus.com`), `apps/regional-api` (`api-wa-1.edayaplus.com`), and transitional `apps/edge-compat-proxy` (`api.edayaplus.com`).
  2. Backfill `control.tenants` and `control.user_school_links` (including `requires_privileged_totp`) while preserving all existing `account_id`, `school_id`, grants, academic history, and R2 file keys.
  3. Implement **all** Cloudflare Service Binding RPC adapters (`adaptor-cf-rpc`) from §5.1 — including invitation claim 2-phase sagas (HTTP terminated on `auth.edayaplus.com`), `school:<zoneId>:<id>` WhatsApp webhook routing, teacher quick-code issuance, contact resolution/verification, notification locale sync, and push revocation tombstones; switch regional auth middleware to stateless edge-cached JWKS + revocation tombstones + sensitive-action live RPC.
  4. Extract Francophone 0–20 grading, cohort placement, progression, CI onboarding/PDF templates, and 1-week cohort scheduling policy into `@edaya/academic-wa-fr` behind the 5 boundary ports; expose `academicCapabilities` in bootstrap; fix `resolver.ts` hardcoded Mon–Fri loop, add optional `resource` (room) occupancy checking, and begin replacing raw-SQL `/20` directory/history averages with precomputed standings.
  5. Split regional queues into `notifications`, `documents`, `webhooks`, `cron` (+ DLQs) on `wa-1`.
  6. **Client Upgrades (`edaya_frontend` & `edaya_mobile`):** Replace all 11 `PUBLIC_API_URL` sites in `webapp`/`webadmin` with `PUBLIC_AUTH_URL` + dynamic `getRegionalClient(regionApiUrl)`; parameterize `createEdayaSchoolClient(baseUrl)` in `edaya_mobile`; ship multi-zone FCM registration and the idempotent Drift SQLite + `SessionLogbookDraftStorage` origin migration (`api.edayaplus.com` → discovered `regionApiUrl`).
- **Exit Criteria:** Rehearsed cutover and rollback on staging synthetic dataset; zero orphaned Drift offline drafts or logbook drafts across origin migration; parity verification of pilot grades, rankings, published PDFs, private files, TOTP MFA, invitation claims, WhatsApp receipts, push revocation, school switching, and `webadmin` masked support reads; wrong-zone and wrong-profile requests rejected (`403`/`404`).

### Phase 2 — Open Platform (Native OAuth 2.1 + Webhooks), Spark Migration & Anglophone WA (`academic-wa-en`)
- **Goals:** Unlock ecosystem extensibility, retire bespoke Spark coupling, and prove multi-system adaptability without forking Workers.
- **Key Deliverables:**
  1. Build the native OAuth 2.1 module (`oauth_clients`, `oauth_authorization_codes`, `oauth_grants`, PKCE S256, school/actor-bound consent) on Control Plane reusing `@edaya/account` sessions + `jose` ES256 JWKS; implement regional OAuth scope intersection middleware.
  2. Build regional `webhook_subscriptions`, `webhook_deliveries`, SSRF guard, HMAC-SHA256 signer, and `edaya-<zone>-webhooks` queue consumer emitting post-commit domain events.
  3. Qualify Open Platform end-to-end with a reference OAuth/webhook client; once the `edaya_spark` repository is available, migrate EDaya Spark to OAuth 2.1 + webhooks + narrowed `s2s_live_` scopes and retire `POST /internal/edaya-spark/resolve-guardian` and `edaya-spark-onboarding.ts`.
  4. Build `@edaya/academic-wa-en` (CA 30–40% + Exam 60–70%, A1–F9 bands, elective streams, GH/NG onboarding packs & report-card templates), complete removal of hardcoded SQL `/20` math & `collate edaya_directory_fr` assumptions, and mount inside the **same** `apps/regional-api` build.
  5. Retire `api.edayaplus.com` compatibility proxy once minimum client versions reach 100% adoption and legacy outboxes have drained.
- **Exit Criteria:** Reference client (and Spark when available) pass consent revocation, lost guardian link, draft-grade invisibility, school suspension, and webhook replay tests; a single `wa-1` deployment simultaneously hosts a `wa-fr` school and a `wa-en` school cleanly, and a multi-school user switches seamlessly between them.

### Phase 3 — North America (`na-1`), International/IB (`academic-ib`) & High-Volume Scale
- **Goals:** Launch true regional data residency in North America, unlock non-cohort credit/section and IB rubric programs, and scale batch workloads independently.
- **Key Deliverables:**
  1. Instantiate `infra/zones/prod-na-1/` via Terragrunt (`api-na-1.edayaplus.com`, North America-pinned Postgres + Hyperdrive, NA-jurisdiction R2 bucket, regional D1 & 4 queues + DLQs) using the identical `apps/regional-api` artifact.
  2. Build `@edaya/academic-na` (`na_courses`, `na_course_sections`, `na_section_enrollments`, category weights, 4.0 weighted/unweighted GPA, credit accumulation, multi-year transcripts, no class ranking), migrate operational tables (`schedules`, `lesson_sessions`, `attendance_sheets`, `assessments`) to nullable `class_group_id` backed by `instructional_group_id`, upgrade SQL authorization (`resource-access-scope.ts`) + Finance auto-billing (`auto-billing-store.ts`) + 9 projection stores for cohort-less students, and add multi-bell grids, N-day/A–B rotating cycle mappers, and student/block occupancy layers behind `SchedulingPolicyPort`.
  3. Build `@edaya/academic-ib` (homeroom + SL/HL groups, Criteria A–D 0–8 → IB 1–7, rubric narratives, TOK/EE/CAS, dual-language transcripts), and ship Stage 3 capability-driven UI updates in `webapp` (Courses & Sections workspace, Student Timetable tab, rubric entry) and `edaya_mobile` (`instructionalGroupId` workspace selection and decoupled Guardian `StudentContextController`).
  4. Load-test peak end-of-term report rendering and extract `apps/regional-jobs` queue Workers (and/or Cloudflare Workflows for term-close orchestration) in zones that hit saturation thresholds.
- **Exit Criteria:** Legal residency verification dossier signed off for `na-1` (PIPEDA/FERPA); multi-region user spanning `wa-1` and `na-1` verified on web and mobile (including multi-zone FCM); cohort-less students verified across authorization scopes and auto-billing; historical reports and transcripts validated against worked school examples for `na-k12` and `ib`; regional failover/restore and Control Plane outage resilience drills pass.
