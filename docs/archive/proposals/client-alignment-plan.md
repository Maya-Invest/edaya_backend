# Client alignment plan (web and mobile)

How to bring `edaya_frontend` and `edaya_mobile` onto the reworked backend and then retire the backend's compatibility surface. The per-file checklist is [client-alignment.md](./client-alignment.md); this document orders that work into reviewable pieces and sets the release gates.

Prepared 2026-11-29 from the current backend working tree and the clients' checked-in generated code.

## Size of the change

Compared with the contract the web client was last generated from, the backend removes 80 routes and adds 29:

- 76 generic write routes (`save`, `batch-save`, `delete`, `batch-delete`) on 19 entities that are now command-only;
- the `attendances` read routes, replaced by `attendance-sheets`;
- `attendance` records lose `date`, `lessonSessionId`, `assessmentId` and `attendanceId` and gain `sheetId`;
- 29 additions: the shared attendance call commands, `get-attendance-call`, `attendance-sheets` reads and 19 edit/remove commands.

Call sites to change:

| | Web (`apps/webapp/src`) | Mobile (`apps/*/lib`, `packages/edaya_shared/lib`) |
| --- | --- | --- |
| Generic writes now command-only | 15 files | none in production code |
| Attendance reads | 6 files | 2 files (guardian) |
| Attendance writes | 4 files (staff record commands) | 3 files (live session, daily page, offline outbox) and the demo client |
| Test files on removed routes | 6 | 4 |

The web app's `webadmin` uses none of the removed routes.

## Principles

- **One backend candidate.** Both clients regenerate from the same pushed backend revision (`bun run repo generate client --ref <branch>` on web, `dart run edaya_repo:repo generate client --ref <branch>` on mobile), as in [the cross-repo workflow](../reference/cross-repo-workflow.md). Regenerating first turns the contract change into compile errors: the type checker produces the worklist, and the checklist explains the replacement for each.
- **Small pull requests, one area each.** Each PR below compiles and passes that repository's verification on its own once the client is regenerated.
- **Backend compatibility stays until devices drain.** The deprecated attendance commands remain on the backend until supported mobile versions no longer send them, including from offline outboxes. Removing them is the last step, not part of the client release.

## Phase 0: backend preparation

| Step | What | Done when |
| --- | --- | --- |
| 0.1 | Commit and push the backend rework to a branch the clients can build from (for example `release/client-alignment`). | The branch passes `bun run repo ci qualify staging`. |
| 0.2 | Seeding: replace the four staff attendance record commands with `submit-attendance` (`tooling/seeding`). | Done 2026-11-29. HTTP seeding takes each call with `get-attendance-call` + `submit-attendance` (unlisted roster pupils are marked present) and finds marks for justification by lesson sheet and pupil; the in-process installer writes submitted sheets and records directly with fixture ids. |
| 0.3 | Compatibility for released mobile builds: attendance record reads keep a deprecated `lessonSessionId` filter and deprecated `date` / `lessonSessionId` fields read from the sheet. | Done 2026-11-29 (`capabilities/attendance/legacy-record-view.ts`, test `test-legacy-attendance-reads.integration.test.ts`). |
| 0.4 | Freeze the contract for the client work: further backend changes that touch it go on the same branch and add rows to the checklist. | The checklist is current. |

## Phase 1: web (`edaya_frontend`)

Start with W0, then W1–W5 in any order (they touch different features); W6 last.

**Status (2026-11-30): done, uncommitted, on `edaya_frontend` branch `feat/backend-client-alignment`.** `bun run verify` passes. The supervised `attendance-ui` browser suite passes. Compared scenario by scenario with a baseline run of `dev` against its last qualified backend, the provisioned journey has no regressions (46 failing scenarios against 649 on the baseline); the remaining failures, and the onboarding and account-settings suites, fail on the baseline too (local environment: student setup through the UI, invitation mail delivery).

| PR | Scope | Checklist section | Size |
| --- | --- | --- | --- |
| W0 | Regenerate the client from the candidate; no code changes. Record the type-check errors as the PR worklist (the PR itself lands with W1). | Release order | XS |
| W1 | Attendance reads: `attendance-sheets`, records by `sheetId`, drop assessment-anchored attendance. | Attendance › Web › Reads | M |
| W2 | Attendance writes: staff screens move to `getAttendanceCall` + `saveAttendanceDraft` / `submitAttendance`, single-mark changes to `correctAttendanceMark`. | Attendance › Web › Writes | M |
| W3 | Assessments, incidents, sanctions catalogue, lessons: `update-*` / `remove-*` commands. | Generic writes › Web | S |
| W4 | People and assignments: teacher profile/status/remove, teacher and staff assignments, staff and guardian removal, class removal; simplify `delete-class-group-cleanup.ts`. | People, access and messaging › Web | M |
| W5 | Announcements: `update-announcement`, `remove-announcement`, `remove-announcement-target`. | People, access and messaging › Web | S |
| W6 | Browser integration fixtures and waits that use removed routes. | Both "Integration tests" rows | S |

Verification for each PR: `bun run verify` in `edaya_frontend`. Before merging W6: the full supervised browser suite (`bun repo test integration`) against the candidate backend.

## Phase 2: mobile (`edaya_mobile`)

**Status (2026-11-30): done, uncommitted, on `edaya_mobile` branch `feat/backend-client-alignment`.** M0 needs no commit: the generated client is not tracked and was already current. `melos run verify` passes analysis and every unit test; its last step (the Apple tooling Ruby test) fails locally on a missing Bundler 2.5.23, which is unrelated. All three live suites pass against this backend checkout: `api`, `guardian_v2` (its history probe looked for the removed `attendanceId` record field; fixed in the test) and `teacher_v2`. `teacher_v2` needed one backend change, now uncommitted in this repository: schedule materialization names the subject's teachers on each lesson (see "Decided during client alignment" in the checklist). The manual offline upgrade run is still to do before release.

| PR | Scope | Checklist section | Size |
| --- | --- | --- | --- |
| M0 | Regenerate the Dart client from the candidate. | Release order | XS |
| M1 | Teacher attendance on the shared commands: live session and daily page; refresh the call after arrival/departure, whose responses changed. | Attendance › Mobile | M |
| M2 | Offline outbox migration: on upgrade, rewrite pending entries to the new command names and `occurrence` bodies, keeping request ids; update the outbox replay list and the demo client. Add a test that replays a pre-upgrade outbox. | Attendance › Mobile | M |
| M3 | Guardian attendance reads through `attendance-sheets`. | Attendance › Mobile | S |
| M4 | Integration test fixtures that use removed routes (`lessonSessions.save`, `incidents.save`, `studentIncidentInvolvements.save`, `classGroups.save`, `teacherAssignments.save`, `guardianLinks.delete`). | Generic writes › Mobile, People › Mobile | S |

M2 is the riskiest change on either side: a lost or double-applied queued attendance draft is a data problem, not a display bug. It needs the replay test before release.

Verification for each PR: `melos run verify`. Before release: the teacher and guardian integration journeys against the candidate backend, plus a manual offline run (queue a draft on the current store build, upgrade, reconnect).

## Phase 3: release

All three are built from the same backend candidate.

1. **Submit the mobile builds to the stores ahead of time**, but hold their release. They need the new backend (`get-attendance-call` and the shared commands do not exist on today's backend).
2. **Release the backend, migration `0078_attendance_sheets.sql` and the web app together**, following the cutover pattern in [the cross-repo workflow](../reference/cross-repo-workflow.md): pause attendance writes, back up, migrate, deploy the backend and web, then reopen writes. The web app must ship in the same window: today's web build uses removed generic writes and `attendances`.
3. **Release the held mobile builds** right after. Current store builds keep working in the meantime: teachers through the teacher-named commands, and both apps' attendance reads through the compatibility filter and fields (step 0.3).

Watch after release: command errors by route, `CORRECTION_PENDING` and version conflicts on attendance, failed outbox replays reported by the teacher app, guardian attendance views that come back empty.

## Phase 4: backend clean-up after adoption

**Status (2026-11-30): prepared, uncommitted, on branch `feat/phase-4-cleanup` in the backend, `edaya_frontend` and `edaya_mobile`.** Not to merge until the gate below holds: the backend branch removes what released mobile builds still call. Details and the choices made are in the checklist's "After the clients ship" section.

Verification on the Phase 4 branches: backend `bun run verify` and the full `bun run test:integration` pass; `edaya_frontend` `bun run verify` passes; `edaya_mobile` `melos run verify` passes analysis and all unit tests (only the local Apple Bundler step fails, as before); the mobile live suites `api`, `guardian_v2` and `teacher_v2` pass against the Phase 4 backend (one `teacher_v2` run failed a logbook navigation check unrelated to attendance and passed on re-run). The web browser journeys were not run.

Before this branch can merge, the Phase 3 release must carry the mobile fix for the deprecated `lessonSessionId` attendance filter (see the checklist's Attendance › Mobile); without it the Phase 2 builds still depend on the read compatibility this branch removes.

Gate: supported mobile versions (the minimum you enforce, or a usage threshold you agree on) all include M1 and M2, and no request with the old attendance command names has been seen for an agreed period, outbox replays included.

- Remove the teacher-named attendance commands and `get-teacher-attendance-call`; keep `teacher-daily-attendance-status` (the teacher home uses it).
- Remove the attendance read compatibility: `capabilities/attendance/legacy-record-view.ts`, its use in `apps/api/src/lib/school-api/entities/operations.ts`, and the deprecated `lessonSessionId` filter and `date` / `lessonSessionId` response fields in `schemas/entities.ts`.
- Remove `record-attendance`, `record-daily-attendance`, `record-lesson-session-attendance`, `record-class-daily-attendance` and `capabilities/attendance/legacy-staff-marks.ts`.
- Rename the public `attendance` entity to `attendance-records` (a second client release: regenerate both clients and rename the resource).

## Risks and open decisions

| Risk or decision | Impact | Proposal |
| --- | --- | --- |
| Released mobile builds read attendance records the pre-sheet way | The guardian list throws on a record without `date`; teacher screens filter records by `lessonSessionId` | Decided and done (step 0.3): the backend serves both until the Phase 4 gate. Assessment-anchored attendance is gone for good, so old builds simply show none. |
| Offline outboxes hold old command names | Replays after the backend removes them would fail | Keep the old names until the Phase 4 gate; M2 rewrites queued entries on upgrade |
| No command deletes a guardian link | Only a mobile test teardown needs it today | Isolate the fixture; add `remove-guardian-link` only if a product flow needs it |
| No native benchmark for the attendance call | Performance of the shared call under staff use is measured only by query counts | Add an attendance-call benchmark during W2/M1 if staff report slowness |
| Web class deletion relied on client-side clean-up | After W4 the server alone decides (`CLASS_GROUP_HAS_DEPENDENCIES`) | Show the server's reason in the UI instead of attempting clean-up |
