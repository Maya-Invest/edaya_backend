# Backend architecture review and clean-up plan (November 2026)

Status: in progress. Phases 0 and 1 are implemented, and Phases 2 to 4 are partly implemented; see [Implementation log](#implementation-log). Reviewed 2026-11-29 against the working tree on `dev`. `bun run check` and the import boundary checks both passed before any change, so every finding is about structure, not a broken build. Findings marked **Correction** were revised during implementation.

## Scope and method

- Measured every workspace: source and test lines, internal dependencies declared in `package.json`, and actual imports.
- Compared the code with the stated architecture in `AGENTS.md`, `README.md`, `docs/reference/integrations-restructure.md` and the September proposal (now [archived](../archive/proposals/backend-architecture-improvement-proposal.md)).
- Read the enforcement tooling (`tooling/repo/lib/boundaries.ts`, `tooling/repo/lib/runtime-boundaries.ts`, ESLint configs) to see which rules actually protect the design.

Size today: `apps/api` about 17k source lines, `@edaya/service` about 38k lines in 350 files, `@edaya/core` 13k, `@edaya/adaptor-postgres` 9k, tooling about 24k.

## What is healthy

- The ports-and-adapters shape is real: the domain packages do not import transport, Drizzle or Cloudflare, and the import checks enforce this.
- Runtime composition is cleanly separated by profile (`runtime/local`, `runtime/worker`, `runtime/in-memory`).
- The Account/identity split is complete and guarded. School code cannot import Better Auth or the Account adaptors.
- Code hygiene is good: there are no `TODO`, `FIXME` or `@ts-ignore` markers, and the typecheck passes across 25 projects.
- Test investment is high (about 22k test lines in the service package alone), with a clear unit vs integration split.

## Findings

Ranked by how much they cost day to day.

### F1 — Two organising schemes coexist in `@edaya/service`

`src/services/{workflows,queries,commands,entities}` is organised by technical layer. `src/capabilities/<domain>` is organised by business area. A topic such as finance is spread across `services/workflows/finance.ts` (1,340 lines), `capabilities/finance/*` (8 files), `services/queries/guardian-payment.ts` and `services/entities/config/finances/`. The package README's "where to put new code" table covers only the layered scheme. New code therefore lands in whichever folder the author last touched.

The 2026-09 proposal said to move to feature modules *after* removing coupling. That move was started (`capabilities/`) but never finished, so the drift is now structural.

### F2 — `SchoolService` is a god facade, rebuilt on every request

- `SchoolApplication.forActor()` runs `new SchoolService(...)` per request. The constructor eagerly built `BaseSchoolService`, 16 workflow classes and the command-handler map, even when the request was a single read. *(Fixed: workflows and command handlers are now built on first use.)*
- About 60 one-line pass-through methods (`getX(input) { return getX(this.baseService, input) }`) duplicate the signatures of the functions they wrap.
- Two calling styles are mixed: workflow classes holding `baseService`, and free query functions taking `baseService` as the first argument. Some workflows are built ad hoc inside methods (`new ReportConfigurationWorkflow(this.baseService)`).
- 85 files take the whole `BaseSchoolService`, and 13 workflows still reach `this.base.repositories` (`timetable-generation.ts` 31 times, `access-control.ts` 11, `conversations.ts` 10). The "explicit repository dependencies" migration is enforced for only 5 workflows.

### F3 — The Postgres adaptor depends on the application layer

`@edaya/adaptor-postgres` declares `@edaya/service` and `@edaya/authorization` as dependencies, and imports from them:

- types: `SchoolRepositories`, `CronJobKey`, `CronJobSchedulePort`, `SchoolSchedulingPort`, `Permission` (from authorization, although `Permission` now lives in core);
- **runtime values:** `computeNextRunAt`, `ASSESSMENT_DUE_SOON_LEAD_DAYS`, `CALENDAR_EVENT_REMINDER_LEAD_HOURS` and event keys. That means scheduling business rules are executed inside the adaptor;
- `AuthorizationError` thrown from `postgres-store.ts`.

The README diagram shows Postgres implementing ports in core only. Ports are actually split across `@edaya/core/ports` and `@edaya/service/ports`, with no written rule for which goes where.

### F4 — Two parallel ways to expose a read endpoint

- The registry route: `CoreQueryConfig` in `apps/api/src/lib/school-api/registry.ts` with a hand-maintained union of about 60 method names.
- Bespoke route files: 33 query routes in `apps/api/src/routes/*.route(s).ts`, each repeating the same 12-line handler (35 copies of `Cache-Control: private, no-store`, 72 copies of the actor check, plus try/catch and `forActor().method()`). They are imported one by one into `app-router.ts`.
- File naming is mixed: `.route.ts` and `.routes.ts`.
- `onboarding.routes.ts` is 605 lines. **Correction:** most of that is request schemas. Orchestration already lives in `@edaya/service` (`registerSchoolWithOwner`, `provisionOnboarding`), so this file only needs the F5 schema move.

### F5 — Command input validation exists only at the HTTP edge

`apps/api/src/lib/school-api/schemas/commands.ts` defines 121 `z.object` schemas, and only one schema comes from `@edaya/core`. The service command handlers do not validate input, so the command contract cannot be reused without the API package. **Correction:** only the HTTP API dispatches school commands. Seeding goes through HTTP and cron does not use commands, so no current caller skips validation. This is a cohesion issue, not a safety gap.

### F6 — Generic CRUD is still broad

31 entities are exposed with `PUBLIC_CRUD` and 5 with `PUBLIC_DELETE`. The September proposal flagged generic writes on stateful entities as a second path around invariants. This needs a per-entity decision, not a blanket change.

### F7 — The cron scheduler is only partly migrated

`SCHEDULER_MODE` is `"active"` in local, staging and production config. The `legacy` and `shadow` paths are still compiled and tested:

- `apps/api/src/cron/scheduler/shadow.ts`, the shadow branch in `entries/worker.ts`, and `advanceShadowRecovery` in the scheduler port and the SQLite adaptor;
- `legacy` heartbeat jobs and `LEGACY_IDENTITY_CLEANUP_CRON`;
- conditionals in `resolve-api-runtime.ts` (local and worker), `build-runtime.ts` and `schedule-background-task.ts`.

Caveat: `SCHEDULER_MODE` is optional, and leaving it unset gives legacy behaviour. That is what the in-memory/test runtime does today, including inline notification drains. Removing legacy means giving tests an explicit inline mode, not only deleting branches.

### F8 — Boundary enforcement is partial and fails silently

- `boundaries.ts` matches imports with a regex, line by line. It has no check on the `package.json` dependency graph, so F3 and the `@edaya/account` dependencies of delivery adaptors pass unnoticed.
- **Correction:** a renamed guarded path does *not* pass silently. The `doctor` layout-identity check already reports rules whose `searchPath` no longer exists.
- Dead rules remain for `@maya-invest/edaya-identity-client`, `apps/cron` and `apps/notify`.
- `runtime-boundaries.ts` checks for exact source strings (`env.RUNTIME === "in-memory"`, `switch (env.RUNTIME)`), so harmless rewrites break it and real regressions get past it.
- Boundary rules are split between `boundaries.ts`, the root `eslint.config.js` and `apps/api/eslint.config.mjs`.

### F9 — Style and layout drift

- There are two formatting regimes. `apps/api` and 8 adaptors (docs, notify, r2, sms, whatsapp, fcm, local-fs, cloudflare-email) use double quotes and semicolons through their own ESLint config. Everything else uses the root single-quote style.
- Tests sit in `src/` for some packages (`adaptor-account`, `domain-account`, `apps/api/src/identity/tests`) and in `tests/` for others.
- Test doubles ship in `@edaya/core` production `src/adapters`. **Correction:** most of these are null-object adapters that in-memory composition and production defaults legitimately use. Only the two `Recording*` classes are test doubles, and three no-op adapters were unused.

### F10 — Stale artefacts and documentation drift

- `package/domain-messaging` and `package/identity-client` are untracked on-disk leftovers: only `.turbo/` and `dist/`.
- `TODO.md` holds a single stale paragraph that still sends readers to the removed `edaya_identity` repo.
- `below-target-sources.json` has been empty since 2026-07.
- The README package map omits `adaptor-cloudflare-email`, `adaptor-fcm`, `adaptor-import-format`, `adaptor-sms`, `adaptor-whatsapp` and `notification-templates`. It also says `bun run repo dev` "starts identity", which is now in-process.
- `docs/` holds 114 Markdown files (about 21k lines). Dated evidence (`staging-readiness-2026-10-0x`, `ci-validation-2026-10-03`, `auth-refactor-validation-2026-09-28`, `timetable-performance-2026-10-05.html`) sits in `docs/reference/` next to living reference pages. Superseded proposals sit in `docs/proposals/`. `docs/sprints/permission-scoping-audit/` contains a Python script and `__pycache__`.

### F11 — Performance smells (to confirm with profiling)

- Per-request construction cost of `SchoolService` (F2).
- 49 `for … of` loops in the service package that await a repository call per iteration. One example is `SchoolApplication.accountRequiresPrivilegedTotp`, which makes one query per staff membership. Some are bounded and fine; each needs a look.
- `docs/performance/` already has a benchmark harness (`bun run test:benchmarks`), so improvements can be measured.

## Target state

Keep the modular monolith and the accepted direction `@edaya/service` → `@edaya/authorization` → `@edaya/core`. This plan does not reopen the authorization design.

```text
apps/api            HTTP mapping only: route factory, OpenAPI decoration, runtime composition
@edaya/service      capabilities/<capability>/{*-workflow.ts,queries/,entity-configs/,ports.ts,schemas.ts}
                    application/{context,ports,errors}   ← all service-owned ports, incl. scheduling
@edaya/authorization  unchanged direction
@edaya/core         school domain model + pure domain rules (incl. cron expression maths)
adaptors            depend on @edaya/core and on ports exported from @edaya/service/ports only
```

Rules to write into `AGENTS.md` and make executable:

1. A port is owned by its consumer. If service use cases call it, it lives in `@edaya/service/ports`; if domain entities need it, it lives in `@edaya/core/ports`.
2. Adaptors may import **types only** from `@edaya/service/ports`. They import no runtime values from service or authorization.
3. Command and query input schemas live with the use case. The API adds `.openapi()` metadata and nothing more.
4. One folder per business capability, under the existing `capabilities/`. A new `modules/` root would have made a third organising scheme. No new code goes under `services/workflows` or `services/queries`.

## Delivery plan

Each step is sized as one reviewable PR and keeps `bun run repo ci qualify staging` green. Phases 0 and 1 are low risk and unblock the rest. Phases 2 to 4 can then run in parallel by capability.

### Phase 0 — Make drift detectable (first)

1. **Dependency-graph check.** Add a `repo check` that reads every workspace `package.json` and asserts an allow-list of internal edges (for example `adaptor-* → core`, `adaptor-* → service/ports` type-only). Start with today's graph as the baseline and the known exceptions listed, so the check passes on day one and the exceptions can only shrink.
2. **Fail when a guarded path is missing.** Make `findBoundaryViolations` report a missing `searchPath` instead of skipping it.
3. **Prune dead rules.** Remove the identity-client and `apps/cron`/`apps/notify` tombstones, and fold the API ESLint `no-restricted-imports` rules into `boundaries.ts`, so there is one source of truth.
4. **Replace string-matching runtime checks** in `runtime-boundaries.ts` with small behavioural tests: resolve the adaptor for each `RUNTIME` and assert the result. Keep the Wrangler config checks.

### Phase 1 — Mechanical clean-up

1. Delete the `package/domain-messaging` and `package/identity-client` leftovers, `below-target-sources.json` (and its two doc references) and `__pycache__` under `docs/sprints`. Rewrite or remove `TODO.md`.
2. Docs triage: move dated evidence and validation reports to `docs/archive/<yyyy-mm>/`, move superseded proposals to `docs/archive/proposals/`, fix the README package map and the `repo dev` description, and add this document's rules to `AGENTS.md`.
3. Retire the scheduler `legacy` and `shadow` modes (F7). Add an explicit `SCHEDULER_MODE: "inline"` or test-only drain for the in-memory runtime first. Then remove `shadow.ts`, `advanceShadowRecovery`, `LEGACY_IDENTITY_CLEANUP_CRON` and the mode conditionals, and make `SCHEDULER_MODE` required. Check which parts of `cron-due-schools.ts` and `cron-job-schedule-store.ts` only the legacy heartbeat uses before deleting them.
4. Move the test doubles out of `@edaya/core` production `src/` into a `@edaya/core/testing` subpath export.
5. Unify formatting in one commit: one ESLint stylistic setting repo-wide, `lint:fix`, and record the commit in `.git-blame-ignore-revs`. Do this when no large branches are open. Agree the quote style first: 75% of the files already use single quotes.

### Phase 2 — API surface consolidation

1. **Query route factory.** Add `defineQueryRoute({ path, methodName, input, output, description })`, which owns cache headers, actor resolution, error mapping and OpenAPI decoration. Port the 33 bespoke routes to it in a few batches, and verify that `package/api-client/src/openapi.json` comes out byte-identical (it is already generated and diffed).
2. **Derive the method-name union.** Replace the hand-written `CoreQueryConfig.methodName` union with a type derived from the service's query catalog, so adding a query cannot desync.
3. Pick one route file suffix (`.routes.ts`) and group routes by capability (`routes/guardian/`, `routes/teacher/`, `routes/platform/`).
4. Move onboarding orchestration still in `onboarding.routes.ts` into `capabilities/onboarding`.
5. **Move command schemas into the service (F5)**, one capability per PR. Export Zod schemas from each service module, have the command executor parse input, and make the API import and decorate them. This is the largest API change, so start with the capability that has the most non-HTTP callers (seeding and cron).

### Phase 3 — Service layer restructuring

Do this per capability, starting with finance or scheduling. Those already have extracted pieces and explicit-dependency guards.

1. Create `modules/<capability>/` and move its workflow, queries, entity configs and `capabilities/<capability>/` files together. Re-export from the package index so callers do not change.
2. Replace `BaseSchoolService` arguments with a per-module dependency object (`Pick<SchoolRepositories, …>` plus named ports). Extend the "explicit repository dependencies" guard to each migrated module; `timetable-generation`, `access-control` and `conversations` are the largest remaining.
3. Make `SchoolService` lazy: build module facades on first access, and replace the pass-through methods with `service.finance.getStatement()`-style module accessors. Keep the old method names as thin delegates until the API route factory (Phase 2.1) has moved over. Then delete them.
4. **Fix F3.** Move `computeNextRunAt` and the cron lead-time constants to `@edaya/core` (pure domain rules). Move `SchoolRepositories` and scheduling ports to `@edaya/service/ports` as a type-only entry point. Have `postgres-store.ts` throw a persistence error that the service maps to `AuthorizationError`. Then drop `@edaya/authorization` from `adaptor-postgres/package.json`, and restrict its `@edaya/service` imports to `import type` from `/ports`.

### Phase 4 — Behavioural tightening

1. **Generic CRUD review (F6).** For each of the 31 `PUBLIC_CRUD` entities, decide whether it is reference data (keep CRUD) or stateful (command-only). Track the decisions in a table in this document, and switch the stateful ones one by one behind the existing command-policy parity tests.
2. **Contain authorization spread.** 125 service files import `@edaya/authorization`. The direction is allowed, but give each module one `access.ts` that is the only importer, so a policy change touches one file per capability.
3. **Performance (F11).** Benchmark request cost before and after Phase 3.3. Review the 49 loops that await a query per iteration, and batch the ones on request paths (starting with `accountRequiresPrivilegedTotp`). Use the existing `test:benchmarks` harness and record results in `docs/performance/`.

## Implementation log

As of 2026-11-29. Nothing below is committed; it sits on top of `dev` in the working tree.

### Done

| Step | Change |
| --- | --- |
| 0.1 | `tooling/repo/lib/dependency-graph.ts` adds a workspace allow-list, rejects undeclared internal imports, and lets adaptors import only `import type` from `@edaya/service` and nothing from `@edaya/authorization`. It runs inside `bun run repo check boundaries`. The exception list is empty. |
| 0.2 | No change needed (see the F8 correction). |
| 0.3 | Replaced the identity-client rules with one rule covering all `package/*/src` (no path imports into apps or tooling) and dropped rules the graph check now covers. Removed the `apps/cron`, `apps/notify`, notify-process, Gotenberg and Better Auth tombstones, plus the string checks already covered by behavioural resolver tests. Added a guard that production code does not import `@edaya/core/testing`. |
| 1.1 | Deleted the `domain-messaging` and `identity-client` leftovers, `below-target-sources.json` and `__pycache__`. Rewrote `TODO.md`. |
| 1.2 | Moved dated evidence and the 2026-06 inspection to `docs/archive/evidence/`, and superseded proposals to `docs/archive/proposals/`, with links rewritten. Fixed the README package map and deduplicated the copy in `integrations-restructure.md`. Added the port-ownership rules to `AGENTS.md` and fixed broken links in living docs. |
| 1.3 | Removed `shadow` scheduling (`shadow.ts`, `advanceShadowRecovery`, `dueBusiness`, `readySources`), the legacy Worker heartbeat, `runHeartbeatJobs`, `latestCronSlot` and `LEGACY_IDENTITY_CLEANUP_CRON`. Worker cron is active-only and logs `scheduler.misconfigured` otherwise. `legacy` is now `inline`, the local and test behaviour. |
| 1.4 | The `Recording*` doubles moved to `@edaya/core/testing`, and the three unused no-op adapters were deleted. |
| 2.1 | `actorQueryHandler` replaces 29 copies of the read-handler boilerplate. It fails type-checking when a result does not serialise to the route's 200 schema. The generated OpenAPI and client are byte-identical. |
| 2.2 | `CoreQueryConfig.methodName` is derived from the service type. |
| 2.3 | All route modules use `.routes.ts`. |
| 3.3 | `SchoolService` builds workflows and command handlers on first use. |
| 3.4 | `AuthorizationError`, the cron expression rules and the reminder lead-time constants moved to `@edaya/core`, with re-exports kept. `@edaya/adaptor-postgres` has no runtime import from the service, and `@edaya/authorization` is now only a dev dependency. |
| 3.1 (pilot) | Finance is consolidated under `capabilities/finance/` (`finance-workflow.ts`, `queries/`, `entity-configs/`), and the explicit-dependency guard now covers that folder. |
| 3.1 + 3.2 timetable | `capabilities/timetable/` now holds `timetable-generation-workflow.ts` and `queries/timetable.ts`. The workflow receives 19 named repositories through the `timetableGeneration` scope instead of 30 reaches into the shared bundle. The shared helpers (`collectNonSchoolDates`, `resolveWeeklyTemplateSpace`, `regeneratableSessionIds`) declare the repositories they read. Homeroom lookups use school-bound reads instead of `AccessFacts`. The guard covers the folder. |
| 3.1 + 3.2 access control | `capabilities/access-control/` now holds `access-control-workflow.ts` and the five staff-permission entity configs. The grant planner takes named `GrantPlanRepositories` for its own reads plus an optional `delegation` input (the actor and the authorization policy's repositories) for delegation checks, so data access and authorization stay separate. The workflow has no remaining reach into the shared bundle, and the guard covers the folder. |
| 3.1 + 3.2 conversations | `capabilities/conversations/conversations-workflow.ts` uses a six-repository `conversations` scope. School-bound reads go through the shared `capabilities/shared/school-bound.ts`, which fails closed with `AuthorizationError` instead of the old `forSchool!` assertions (now used by timetable too). The business-preferences workflow got its own scope. One guard rule now covers all of `capabilities/`, except the generic import engine, which addresses repositories by key. |
| Attendance model | Rebuilt around one sheet per call (lesson or class daily entry); see [attendance-model-rebuild.md](./attendance-model-rebuild.md). Includes a data-preserving migration that archives rows it cannot carry over. |
| 3.1 + 3.2 all remaining capabilities | Every legacy file in `services/workflows/` (27) and `services/queries/` (22) moved to `capabilities/<area>/` (academics, assessments, students, setup, invitations, scheduling, subject-enrollment, corrections, notifications, behavior, communications, documents, family-feedback, dashboard, shared). Both folders are gone. Classes that still read the broad repository bundle got explicit scopes (`workflowBase`, `gradingConfiguration`, `reportConfiguration`, `notificationTemplates`, `teacherCorrections`, extended `academics`, `setup`, `student`). Two helpers were narrowed to what they read (`assertTeacherWorkflowWrite`, `invalidateReportConfiguration`). The boundary check now rejects reintroducing either folder. |
| Attendance commands | One call command family for staff and teachers (`save-attendance-draft`, `submit-attendance`, `record-attendance-arrival`, `record-attendance-departure`, `get-attendance-call`) plus `correct-attendance-mark` for staff who validate attendance. Attendance moved to `capabilities/attendance/` with an explicit repository scope; the teacher-named commands and the four staff record commands remain as deprecated aliases until clients switch. The OpenAPI change is additive only. |
| Config linter | `tests/services/managed-entities/config-linter.test.ts` now scans every `capabilities/<area>/entity-configs/` folder as well as the legacy config root. Moving the finance configs in the pilot had quietly removed them from its checks; they are covered again. |
| 1.5 formatting | One style repo-wide: the root `eslint.config.js` (antfu defaults: single quotes, no semicolons, two-space indent). The API and eight adaptor configs (double quotes, semicolons) and the codegen tab style are gone; their non-style rules moved into the root config as file-scoped blocks. The API and those adaptors keep `perfectionist/sort-imports` off so no import moved. `lint:fix` reformatted 438 files; every changed file except the two edited configs parses to the same syntax tree as before. The commit is listed in `.git-blame-ignore-revs`. |
| 3.1 entity configs | All 53 entity configs moved from `services/entities/config/<context>/` to `capabilities/<area>/entity-configs/`; `services/entities/config/index.ts` remains as the registry barrel, and the config linter fails if anything else is added there. |
| Family feedback split | `family-feedback-workflow.ts` (1,595 lines) became a 59-line delegating class plus `context.ts` (shared lookups and projections), `templates.ts`, `campaigns.ts`, `responses.ts`, `family-feedback-reads.ts`, `audience.ts`, `scheduler.ts` and `types.ts`. Public API unchanged. |
| Import order | The API and the eight delivery/storage adaptors now follow the root `perfectionist/sort-imports` order like every other package. |
| 4.2 authorization containment | Each capability imports `@edaya/authorization` only through its own `access.ts` (23 areas); a boundary rule rejects direct imports elsewhere in `capabilities/`. |
| 2.5 command schemas | 156 command input schemas and their helpers moved to `capabilities/<area>/command-schemas.ts` (plain zod, field builders in `shared/command-schema-fields.ts`). The API keeps one `.openapi('Name')` line per schema; the generated OpenAPI is byte-identical. 58 stay in the API: 40 already wrap core schemas, and 18 build on named OpenAPI components. |
| 4.3 performance | Per-item reads on request paths are batched: the corrections inbox page (four reads per row → four per page), curriculum lookups in logbook corrections, guardian and pupil lookups in notification handlers and recipient resolution, report-module subject assignment, and the due-assessment scan. The privileged-TOTP sign-in check issues its independent reads together and checks school memberships in parallel. Benchmarks in [docs/performance](../performance/backend-rework-2026-11.md). Loops left sequential are writes whose order matters (finance settlements, subject-enrollment persistence, permission grants). |
| 3.2 explicit dependencies (all capabilities) | Standalone capability functions and entity-config helpers now declare their repositories: `repositoriesOf(owner, keys)` (an identity function that only narrows the type), `accessRepositoriesOf` for code that builds its own `AccessPolicies`, or `Pick<SchoolRepositories, …>` parameters, computed with the type checker so each list is exactly what the function reads, including what it passes on. That covers about 330 full-bundle reads across about 150 files. The subject-enrollment helpers share `SubjectParticipationRepositories`, and the student workflow reads them through its `student` scope instead of a broad field. A type-aware test (`capability-repository-dependencies.test.ts`) fails on any new read from the full bundle outside the engine seams (entity-config factories, the notification trigger and handler registries, `prepareBatch`). |

### Remaining

Nothing on the backend. Every exposure decision in 4.1 is made (see the table below), and the work that needs the web and mobile apps (switching to the new commands, then removing the deprecated attendance commands and renaming `attendance`) is tracked in [client-alignment.md](./client-alignment.md).

### Attendance findings (2026-11-29)

**Correction:** `attendance` and `attendances` are not two exposures of one concept.

| Public name | Entity | What it is | Gates today |
| --- | --- | --- | --- |
| `attendances` | `Attendance` | Class-wide daily attendance occurrence (primary-school daily mode) | None: no save or delete gate, and explicitly exempted in the config linter |
| `attendance` | `AttendanceRecord` | One student's mark for a lesson, assessment or daily occurrence | Roster membership, no correction of reviewed records, justification rules |

- **Writers:** every production writer uses commands (`recordAttendance`, `recordClassDailyAttendance`, `recordDailyAttendance`, `recordLessonSessionAttendance`, `saveTeacherAttendanceDraft`, `submitTeacherAttendance`, `recordTeacherAttendanceArrival`, `recordTeacherAttendanceDeparture`, `requestAttendanceJustification`, `reviewAttendanceJustification`). That covers seeding over HTTP and the mobile teacher app. The web app only reads.
- **Generic writes:** no client or test calls the generic HTTP write routes for either entity. Generic `save` appears only in-process (seeding's in-process adapter and test helpers), which a route change does not affect.
- **Decision (2026-11-29): both are now `COMMAND_ONLY`.** Their generic `save`, `batch-save`, `delete` and `batch-delete` routes are removed; reads are unchanged. The original recommendation was to make both `COMMAND_ONLY`. This removes unguarded occurrence deletes and a second path for record changes that bypasses the teacher-correction lifecycle. Renaming the public names to `attendance-records` and `attendance-occurrences` would remove the naming trap, but it breaks the web and mobile readers, so do it later in a coordinated client release.

### Generic CRUD decisions needed (4.1)

Suggested classification of the `PUBLIC_CRUD` entities (31 at review time, 12 now: reference data and school setup, kept by decision). *Reference* keeps generic CRUD; *stateful* should become command-only once the frontend uses commands.

| Suggested | Entities |
| --- | --- |
| Kept generic (decided 2026-11-29) | `schools`, `academic-periods`, `academic-years`, `grade-levels`, `grade-scales`, `period-definitions`, `subject-categories`, `resources`, `resource-assignments`, `schedules`, `teacher-unavailabilities`, `calendar-events` |
| Decided | `message-deliveries` is now `COMMAND_ONLY` (2026-11-29). Deliveries change only through `recordDelivery`, `applyDeliveryEvent`, `markDeliveryRead` and the notification pipeline; the generic `save`, `batch-save`, `delete` and `batch-delete` routes are removed. |
| Decided | `attendance` and `attendances` are now `COMMAND_ONLY` (2026-11-29); see Attendance findings. |
| Decided | `assessments`, `incidents`, `student-incident-involvements`, `disciplinary-actions`, `student-disciplinary-actions` and `lesson-sessions` are now `COMMAND_ONLY` (2026-11-29). New commands cover what clients wrote generically: `update-assessment`, `remove-assessment`, `update-incident`, `remove-incident`, `remove-disciplinary-action`, `update-lesson-session`. Client changes are listed in [client-alignment.md](./client-alignment.md). |
| Decided | `staff-members`, `staff-assignments`, `teachers`, `teacher-assignments`, `guardians`, `guardian-links`, `announcements`, `announcement-targets`, `student-notes` and `class-groups` are now `COMMAND_ONLY` (2026-11-29), with 13 new commands for the writes clients still made generically; see [client-alignment.md](./client-alignment.md). `schools` keeps generic writes with the setup entities. |

## Risks

| Risk | Mitigation |
| --- | --- |
| Large moves conflict with in-flight branches | Move one capability per PR; re-export from old paths for one release; run the formatting change only when the queue is quiet |
| Moving schemas changes the generated OpenAPI or client | Generate and diff `openapi.json` and `schema.d.ts` in every Phase 2 PR; any diff must be intentional |
| Retiring legacy scheduling breaks tests that rely on inline drains | Introduce the explicit inline mode before deleting anything; keep `test-request-notification-drain.test.ts` as the guard |
| Boundary checks start failing on day one | Baseline current exceptions explicitly, then burn them down |

## Definition of done

- The dependency-graph check passes with an empty exception list. `adaptor-postgres` has no runtime import from `@edaya/service` or `@edaya/authorization`.
- `services/workflows` and `services/queries` no longer exist; every capability lives under `capabilities/`.
- No bespoke query handler boilerplate in `apps/api/src/routes`; `CoreQueryConfig.methodName` is derived.
- `SCHEDULER_MODE` has no `legacy` or `shadow` value.
- `docs/reference/` contains only living reference pages, and the README package map matches `package/`.
