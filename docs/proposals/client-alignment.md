# Client alignment (web and mobile)

## Operator dashboard and school channels

Webadmin uses the paged school lookup, directory and activity filters, current issue counts and audited delivery trends. School owners edit notification channels in the school application. Both web clients use the extended revisioned settings contract. Mobile can continue omitting these fields. Legacy schools retain existing delivery rules until configured. No SQL migration is required.

## Platform admin entry point

The operational admin implementation uses Account OTP/MFA and platform admission independently of school profiles. The backend and both generated clients must ship as the same candidate.

- [x] Webadmin: operator permissions/lifecycle, settings, schools and organizations, email creation invitations, integration credentials, cases/consented support, account diagnostics, operations, audit and usage metrics.
- [x] School web app: creation invitation hash links and admission-bound onboarding (including already-linked operators), ownership transfer, school preferences, owner support and consent. `/support` boots Account-only and remains available to the current owner during suspension.
- [x] Web portraits: read the effective cap when opening the crop workflow and again before uploading; no active environment fallback.
- [x] Mobile: regenerate `schoolCapabilities`, refresh the effective portrait cap before cropping/upload, and expose teacher-code login only when Account discovery advertises it. Backend policy also rechecks continuing teacher-code sessions.
- [x] Verified allowlisted bootstrap emails receive all current platform permissions, including existing active operators; inactive operators remain blocked. The explicit reviewed-grant CLI remains available for ordinary operators.
- [ ] **Blocked — Spark repository absent:** consume authenticated `/core/school-administration/capabilities`, deny suspended/disabled access on every request and job including cached data, preserve the credential-vault handoff, and qualify suspension/reactivation. Spark policy edits and managed `edaya-spark` credential creation/edit/rotation/revocation remain rejected by the API and unavailable in the admin UI until the vault handoff and enforcement are qualified. Existing onboarding provisioning retains its established handoff. The backend guardian resolver excludes suspended or Spark-disabled schools and fails closed on unavailable policy; this does not qualify Spark cached data, sessions or jobs.

School migration `0079_platform_administration.sql` adds platform-scoped journals/settings/usage, `0080_s2s_action_scopes.sql` freezes legacy integration scopes, and Account migration `0008_platform_administration.sql` adds durable session-revocation receipts and audit projection. Initialize settings from the deployed legacy values once; persisted settings then govern runtime reads. Existing active bootstrap administrators reconcile their permissions on the next platform request; review explicit CLI grants for other existing operators. Account transactions and their public-history projection remain separate; no distributed transaction is assumed. Previously issued storage URLs keep their existing validity (at most fifteen minutes).

The cross-repository fixture `tooling/integration-tests/src/browser/admin-fixture.integration.test.ts` is invoked by frontend `test:integration:webadmin`. It uses disposable databases and captured email/OTP only. Qualification evidence and remaining limits are maintained in the workspace plan `bin/admin-implementation-2026-12-02/verification.md`.

What `edaya_frontend` and `edaya_mobile` must change to match the reworked backend, and what the backend removes once they have. This is a living checklist: add to it whenever a backend change needs client work, and tick items off in the client PRs.

Status: the backend changes below are in place (2026-11-29). Web (Phase 1) is done on `edaya_frontend` branch `feat/backend-client-alignment` (2026-11-30, uncommitted); mobile has not started. The phased plan is in [client-alignment-plan.md](./client-alignment-plan.md).

Web behaviour notes:

- Staff attendance writes go through one helper (`apps/webapp/src/lib/api/attendance-call.ts`): before a call is submitted, marks join its draft and the call is submitted once every pupil on the roster has a mark; after submission each changed mark is corrected with `correctAttendanceMark`, which needs `ATTENDANCE_VALIDATE`.
- Recording one pupil's absence from the pupil profile now joins the class's daily call: it stays a draft until the class call is submitted, instead of creating a record on its own.
- Attendance days and lesson views show a draft call's marks; the days list counts them as recorded, so the complete/partial/unmarked filters keep their meaning.
- Assessments no longer show or record attendance of their own.

## Release order

The backend already removed the generic write routes listed below, and migration `0078_attendance_sheets.sql` changes how attendance is stored. Deploy that backend together with, or after, the web and mobile releases that stop using those routes. A backend deployed alone breaks the affected screens.

1. Regenerate the API clients from `package/api-client/src/openapi.json` (web) and the Dart client (mobile). The entity resources for the entities below lose `save`, `batchSave`, `delete` and `batchDelete`; the new commands appear under `commands`.
2. Ship the client changes in this document.
3. Deploy the backend (including migration 0078).
4. Then run the backend clean-up in [After the clients ship](#after-the-clients-ship).

## Generic writes replaced by commands

Decided 2026-11-29: `assessments`, `incidents`, `student-incident-involvements`, `disciplinary-actions`, `student-disciplinary-actions` and `lesson-sessions` are command-only. Their read routes (`get`, `list`, `count`) are unchanged.

| Today (generic route) | Replace with | Notes |
| --- | --- | --- |
| `assessments.save` (edit) | `update-assessment` `{ assessmentId, classSubjectId?, title?, description?, maxScore?, coefficient?, attachments?, lessonSessionId?, startsAt?, endsAt?, dueAt? }` | Send only the fields that change; `null` clears `description`, `lessonSessionId` and the timing fields. Kind, class, period and marks state cannot change here. Returns the assessment. |
| `assessments.delete` | `remove-assessment` `{ assessmentId }` | Returns `{ message }`. |
| `assessments.save` (create) | `create-assessment` (already used by the web) | No change. |
| `incidents.save` (edit) | `update-incident` `{ incidentId, title?, description?, kind?, date?, lessonSessionId? }` | Status, resolution and reporter follow `resolve-incident` / `resolve-incident-with-outcomes`. Teachers keep `edit-teacher-incident`. |
| `incidents.delete` | `remove-incident` `{ incidentId }` | |
| `disciplinary-actions.delete` | `remove-disciplinary-action` `{ disciplinaryActionId }` | Creating and editing already use `configure-disciplinary-action`. |
| `lesson-sessions.save` (label or subject) | `update-lesson-session` `{ lessonSessionId, displayLabel?, classSubjectId? }` | Timing stays on `reschedule-occurrence`, cancellation on `cancel-lesson-session`. Lesson notes go through the logbook commands; the backend already rejected note changes through `save`. |
| `student-disciplinary-actions.*`, `student-incident-involvements.*` | `apply-disciplinary-action`, `update-student-disciplinary-action-status`, `add-student-involvement` | No client writes these generically today. |

### Web (`edaya_frontend/apps/webapp`)

- [x] `src/lib/api/mutations/evaluation.mutations.ts` (edit): `client.entities.assessments.save` → `client.commands.updateAssessment` with the changed fields only (drop the read-modify-write of the whole entity).
- [x] `src/routes/(app)/classes/[classId]/evaluations/evaluations-page.svelte.ts`: edit → `updateAssessment`; delete → `removeAssessment`.
- [x] `src/routes/(app)/school/events/lib/incident-detail-mutations.ts`: edit → `updateIncident` (no `updatedAt`; the server sets it); delete → `removeIncident`.
- [x] `src/routes/(app)/configuration/other/discipline/discipline-page.svelte.ts`: delete → `removeDisciplinaryAction`.
- [x] `src/lib/api/mutations/planning.mutations.ts`: after `rescheduleOccurrence`, replace `lessonSessions.save(buildLessonSessionSavePayload(...))` with `updateLessonSession({ lessonSessionId, displayLabel, classSubjectId })`. Retire `src/lib/api/lesson-session-save-payload.ts`; notes go through the logbook.
- [x] `src/lib/school/delete-class-group-cleanup.ts`: remove the lesson-session, assessment and attendance deletes. A class group can only be deleted when it has no class subjects (class subjects cannot be deleted), and lessons and assessments always belong to a class subject, so those lists are empty whenever the final delete can succeed. The attendance deletes already fail: attendance has been command-only since the attendance rebuild. Update `tests/lib/school/delete-class-group-cleanup.test.ts` to match.
- [x] Integration tests: `tests/integration/support/catalog-workflows.ts` waits on `/entities/assessments/save` and `/entities/assessments/delete`; wait on the command routes instead. `tests/integration/setup/journey-api.ts` creates lessons with `/core/entities/lesson-sessions/save`; create them through the timetable (schedules plus generation) or a backend-side fixture.

### Mobile (`edaya_mobile`)

No production code writes these entities generically. Tests do:

- [x] `apps/teacher/test/integration/teacher_workflows_integration_test.dart`: lesson fixtures (`lessonSessions.save`), an incident (`incidents.save`) and an involvement (`studentIncidentInvolvements.save`). Use `record-incident` and `add-student-involvement`, and create lessons through the timetable. Done: lessons come from `createLessonFixture` (`tooling/integration_tests/lib/src/harness/live_fixtures.dart`), which saves a one-off schedule with `save-schedule` and labels the lesson with `update-lesson-session`. The teacher records the incident and involvement, as the app does. The "lesson now" scenario moves a fixture lesson to now with `reschedule-occurrence`; it is on the teacher's timetable because materialization names the subject teachers (see Decided during client alignment).
- [x] `tooling/integration_tests/test/teacher_portal_integration_test.dart`: lesson fixture (`lessonSessions.save`). Uses `createLessonFixture`.
- [x] `packages/edaya_shared/test/offline_demo_test.dart`: copies demo lessons with `lessonSessions.save`; check whether the offline demo client still exposes `save` after regeneration. It does not (the generated client refuses generic writes on command-only entities), so the test seeds the copies through the demo store.

## People, access and messaging writes replaced by commands

Decided 2026-11-29: `staff-members`, `teachers`, `guardians`, `guardian-links`, `staff-assignments`, `teacher-assignments`, `announcements`, `announcement-targets`, `student-notes` and `class-groups` are command-only. Reads are unchanged. Twelve entities keep generic writes (reference data and school setup): `schools`, `academic-years`, `academic-periods`, `period-definitions`, `grade-levels`, `grade-scales`, `subject-categories`, `resources`, `resource-assignments`, `schedules`, `calendar-events`, `teacher-unavailabilities`.

| Today (generic route) | Replace with | Notes |
| --- | --- | --- |
| `teachers.save` (name, contact, identity, photo) | `update-teacher-profile` `{ teacherId, firstName?, lastName?, identifier?, sourceFullName?, email?, phone?, photoUrl? }` | `null` clears an optional field. Same photo checks as staff portraits. |
| `teachers.save` (`isActive`) | `update-teacher-status` `{ teacherId, isActive }` | |
| `teachers.delete` | `remove-teacher` `{ teacherId }` | |
| `teacher-assignments.save` | `assign-teacher` (the assignment: `id`, `teacherId`, `academicYearId`, `kind`, `classGroupId?`, `classSubjectId?`, `responsibility?`, `status?`, `startsAt?`, `endsAt?`) | Creates or updates; the server keeps `createdAt` and sets `updatedAt`. |
| `teacher-assignments.delete` | `remove-teacher-assignment` `{ teacherAssignmentId }` | |
| `staff-assignments.save` (school-wide fallback) | `assign-staff` (any scope) | The scoped `assign-staff-to-class`, `-class-subject` and `-lesson-session` stay. |
| `staff-assignments.delete` | `remove-staff-assignment` `{ staffAssignmentId }` | |
| `staff-members.delete` | `remove-staff-member` `{ staffId }` | Edits already use `update-staff-member-profile` / `-status`. |
| `guardians.delete` | `remove-guardian` `{ guardianId }` | Edits already use `update-guardian-profile`. |
| `class-groups.delete` | `remove-class-group` `{ classGroupId }` | Refused with `CLASS_GROUP_HAS_DEPENDENCIES` while the class has pupils, subjects, lessons, assessments, incidents or other history. |
| `announcements.save` (edit) | `update-announcement` `{ announcementId, title?, content?, priority?, expiresAt? }` | Publishing stays on `publish-announcement`. |
| `announcements.delete` | `remove-announcement` `{ announcementId }` | |
| `announcement-targets.delete` | `remove-announcement-target` `{ announcementTargetId }` | |
| `student-notes.*`, `guardian-links.*` | `create-student-note`, `update-student-note`, `link-guardian-to-student`, `update-guardian-student-link` | No client writes these generically today. There is no command to delete a guardian link. |

### Web

- [x] `src/lib/api/mutations/profile-photo.mutations.ts`: teacher branch → `updateTeacherProfile({ teacherId, photoUrl })`.
- [x] `src/routes/(app)/school/teachers/lib/teacher-detail-mutations.ts`: profile save → `updateTeacherProfile` (changed fields only); status save → `updateTeacherStatus`; delete → `removeTeacher`; assignment save/delete → `assignTeacher` / `removeTeacherAssignment`.
- [x] `src/routes/(app)/configuration/tools/teacher-assignments/lib/teacher-assignments-mutations.ts`: `assignTeacher` / `removeTeacherAssignment`.
- [x] `src/lib/api/mutations/staff-assignments.mutations.ts`: replace the `staffAssignments.save` fallback with `assignStaff`; delete → `removeStaffAssignment`.
- [x] `src/routes/(app)/configuration/structure/classes/classes-page.svelte.ts`: staff assignment save/delete → `assignStaff` (or the scoped command) / `removeStaffAssignment`.
- [x] `src/routes/(app)/school/staff/lib/staff-detail-mutations.ts`: delete → `removeStaffMember`.
- [x] `src/routes/(app)/school/guardians/lib/guardian-detail-mutations.ts`: delete → `removeGuardian`.
- [x] `src/lib/api/mutations/academic.mutations.ts`: class delete → `removeClassGroup`.
- [x] `src/lib/school/delete-class-group-cleanup.ts`: the teacher- and staff-assignment deletes → `removeTeacherAssignment` / `removeStaffAssignment` (or drop the pre-clean-up and let `removeClassGroup` report what blocks it).
- [x] `src/routes/(app)/school/announcements/lib/announcement-detail-mutations.ts`: edit → `updateAnnouncement`; target delete → `removeAnnouncementTarget`; delete → `removeAnnouncement`.
- [x] Integration tests that wait on or call the removed routes: `tests/integration/permission-profiles-browser.ts` (`staff-members/delete`), `tests/integration/setup/journey-context.ts` (`announcement-targets/delete`), `tests/integration/setup/journey-api.ts` (`teachers/save`, `teacher-assignments/save`, `staff-members/save`), `tests/integration/support/secondary-accounts.ts` and `tests/integration/support/assignment-workflows.ts` (`teacher-assignments/save` and `/delete`).

### Mobile

- [x] `apps/teacher/test/integration/teacher_workflows_integration_test.dart`: creates a class (`classGroups.save`) and a teacher assignment (`teacherAssignments.save`); use `create-class-group` and `assign-teacher`.
- [x] `apps/guardian/test/integration/guardian_features_integration_test.dart`: tears down with `guardianLinks.delete`; no command deletes links, so isolate the fixture instead (or end the link with `update-guardian-student-link`). `update-guardian-student-link` cannot end a link, so the teardown is gone: the link stays for the rest of the suite's seeded school, and the second guardian's scenarios only require more than one child.

### Backend (done)

- Seeding over HTTP now uses `assign-teacher` for teacher assignments and `update-teacher-profile` for teacher photos.

## Attendance

Details and command shapes are in [attendance-model-rebuild.md](./attendance-model-rebuild.md#client-step-remaining). Contract changes since the clients' current generated code: `attendances` is gone (read `attendance-sheets`); an `attendance` record has `schoolId` and `sheetId` instead of `date`, `lessonSessionId`, `assessmentId` and `attendanceId`; assessment-anchored attendance no longer exists; `record-attendance` requires `lessonSessionId`.

### Web

Reads (join records to their sheet for the date and lesson):

- [x] `src/lib/api/attendance-data.ts`: `entities.attendances.get` / `.list` → `entities.attendanceSheets`; record filters by `attendanceId`/`date` → by `sheetId`.
- [x] `src/lib/api/session-detail-data.ts`: records by `lessonSessionId` → the lesson sheet (`lesson:<lessonSessionId>`); drop the `assessmentId` branch.
- [x] `src/lib/api/student-drawer-data.ts`: drop `assessmentIds`; lessons through sheets; `entities.attendances.list` → `attendanceSheets`.
- [x] `src/lib/api/school-life-data.ts`, `src/lib/api/people-data.ts`: record filters by `lessonSessionId` → `sheetId`.
- [x] `src/lib/smart-components/attendance-review/attendance-review-state.svelte.ts`: record `date`/lesson now come from the sheet. `reviewAttendanceJustification` is unchanged.

Writes (staff currently use the four deprecated record commands):

- [x] `src/routes/(app)/classes/[classId]/timetable/[id]/(tabs)/attendance/session-attendance-tab.svelte.ts` (`recordAttendance`, `recordLessonSessionAttendance`) and `src/routes/(app)/classes/[classId]/attendance/attendance-page.svelte.ts` and `[[id]]/attendance-day-detail.svelte.ts` (`recordClassDailyAttendance`, `recordDailyAttendance`): load with `getAttendanceCall({ occurrence })`, then `saveAttendanceDraft` / `submitAttendance` with `{ requestId, expectedVersion, occurrence, entries }`. After submission, staff with `ATTENDANCE_VALIDATE` change one mark with `correctAttendanceMark`; other staff request a correction.
- [x] `src/routes/(app)/school/students/[[id]]/(tabs)/attendance/student-attendance-tab.svelte.ts` (`recordDailyAttendance` for one pupil): `correctAttendanceMark` on the existing record, or the class daily call when no sheet exists yet.
- [x] `src/lib/school/delete-class-group-cleanup.ts`: remove the `attendances` reads and deletes (see the generic-writes section).

### Mobile

- [x] Teacher app, `apps/teacher/lib/features/session/live_session_controller.dart` and `apps/teacher/lib/features/classes/daily_attendance_page.dart`: `get-teacher-attendance-call` → `get-attendance-call` with `{ occurrence }` instead of `{ anchor }`; `save-teacher-attendance-draft` / `submit-teacher-attendance` → `save-attendance-draft` / `submit-attendance` (same body with `occurrence`); `record-teacher-attendance-arrival` / `-departure` → `record-attendance-arrival` / `-departure`, whose responses are `{ version, record }` and `{ version, departedAt }` rather than the call state, so refresh the call after them.
- [x] Offline outbox, `packages/edaya_shared/lib/src/offline/teacher_outbox_sync.dart` and `teacher_outbox_models.dart`: queued entries are stored with the old command names and `anchor` bodies. On upgrade, rewrite pending entries to the new names and `occurrence`, keeping their request ids so a replay is still idempotent. The backend keeps the old names until devices have drained (see the release order). Done at replay time rather than in storage: `upgradeLegacyAttendancePayload` (`packages/edaya_shared/lib/src/api/attendance_call.dart`) rewrites each entry as it is sent, with the same request id; `packages/edaya_shared/test/teacher_outbox_sync_test.dart` replays pre-upgrade draft and departure entries. Departures were missing from the replayed workflow commands and are now included.
- [x] Demo client, `packages/edaya_shared/lib/src/demo/demo_teaching.dart`: answer the new command and query names. It answers both families and accepts `anchor` or `occurrence`, and demo records carry `sheetId`.
- [x] Guardian app, `apps/guardian/lib/features/calendar/session_detail_controller.dart` and `packages/edaya_shared/lib/src/api/attendance_data.dart`: records no longer carry `date` or `lessonSessionId`; read the sheet (`attendance-sheets`) for the date and lesson. Until the plan's clean-up gate, the backend keeps serving deprecated `date` and `lessonSessionId` on records and accepts a `lessonSessionId` filter, so released builds keep working; new code must not rely on them.
- [x] **Missed in Phase 2, must ship with Phase 3:** the teacher app's session and calendar screens list a lesson's records with the deprecated `lessonSessionId` filter (`packages/edaya_shared/lib/src/common/utils/entity_query.dart` `attendanceForOccurrence`, used through `listAttendanceForOccurrence`). Fixed on `feat/phase-4-cleanup` (filter by `sheetId: lesson:<id>`; assessments read nothing); the same change (`entity_query.dart`, `attendance_data.dart`, `test/attendance_data_test.dart`) must also land on `feat/backend-client-alignment` before the Phase 3 release. Ported 2026-11-30 (uncommitted, in the `edaya_mobile-alignment` worktree on that branch); `edaya_shared` and teacher unit tests pass there against a client generated from backend `dev`. Otherwise the new builds still depend on the read compatibility and the Phase 4 gate cannot be met by them. The integration tests' attendance filters (`teacher_portal_harness.dart`, `teacher_workflows_integration_test.dart`) moved the same way.
- [x] Teacher home keeps `getTeacherDailyAttendanceStatus`; there is no shared replacement and none is planned.

### Seeding (backend)

- [x] `tooling/seeding` no longer calls the four staff record commands: HTTP seeding uses `get-attendance-call` + `submit-attendance`, and the in-process installer writes submitted sheets directly (2026-11-29).

## After the clients ship

Backend clean-up, once no client calls the old surface. **Prepared 2026-11-30 on branch `feat/phase-4-cleanup` in all three repositories, uncommitted; merge only once the plan's Phase 4 gate holds.**

- [x] Remove the teacher-named attendance commands and query (`save-teacher-attendance-draft`, `submit-teacher-attendance`, `record-teacher-attendance-arrival`, `record-teacher-attendance-departure`, `get-teacher-attendance-call`) once supported mobile versions no longer send them, including from offline outboxes. Keep the `teacher-daily-attendance-status` route: the teacher home uses it. The core `attendanceCallSchema` (the `anchor` form) is gone too; the shared call schemas define the occurrence directly. The departure response schema is now named `AttendanceDepartureResponse`.
- [x] Remove `record-attendance`, `record-daily-attendance`, `record-lesson-session-attendance`, `record-class-daily-attendance` and `capabilities/attendance/legacy-staff-marks.ts`. Tests that used them now go through `submit-attendance` (or `correct-attendance-mark`); tests that only covered those commands were deleted. One behaviour went with them: the old daily command refused a class whose attendance mode is per lesson, and the shared call does not check the mode (see Still to decide).
- [x] Remove the attendance read compatibility (`capabilities/attendance/legacy-record-view.ts`, its use in the API entity operations, and the deprecated `lessonSessionId` filter and `date` / `lessonSessionId` record fields).
- [x] Rename the public `attendance` entity to `attendance-records`. The URL changed (`/core/entities/attendance-records/...`); the client resource keeps its name (`entities.attendance` on the web, `client.attendance` in Dart) because client bindings are keyed by the service key, which also names persisted data (correction targets, audit resource types) and the seeding catalog. Web: regenerated client, one integration path. Mobile: regenerated client; the offline demo serves `attendance-records` from its existing `attendance` table so saved demo schools keep working.

Mobile clean-up on the same branch:

- `tooling/integration_tests/lib/src/harness/teacher_portal_harness.dart` (`recordLessonAttendance`) still used the teacher-named commands, missed in Phase 2; it now uses the shared commands.
- The offline demo answers only the shared names.
- The teacher outbox no longer replays a bare attendance mark (an entry with no command, from builds before attendance calls) through `record-attendance`. The server already refused that command from teachers, so such an entry could never succeed; it now fails as a retired write with a message asking the teacher to take the register again (`retiredLegacyAttendance`).
- Regenerating the Dart client removed the typed legacy methods (`getTeacherAttendanceCall`, `saveTeacherAttendanceDraft`, `submitTeacherAttendance`, `recordAttendance`); the offline demo test now uses the shared ones.
- Kept on purpose: the outbox upgrade (`upgradeLegacyAttendancePayload`), so a device that still holds an old entry upgrades it locally rather than sending a removed command; and the guardian record parser's `date` / `lessonSessionId` fallback, which also reads rows from the guardian occurrence query.

## Still to decide

The twelve entities that keep generic writes are listed above; switching any of them later adds rows here. Found during the mobile work:

- **Lessons already materialized before 2026-11-30 name no teachers.** New and re-materialized lessons now do (see Decided below). Older lessons stay off teacher timetables until their schedule is materialized again, which only refreshes pending, non-exception lessons. Decide whether production needs a one-off backfill.

## Decided during client alignment

- **2026-11-30: scheduled lessons name their teachers.** `materialize-schedule` (and `save-schedule`, which materializes) sets each lesson's `timetableTeacherIds` to the teachers with an active subject assignment for its class subject covering that lesson; a resync replaces them. Before, only timetable generation set the field, so lessons from manual or one-off schedules, including every lesson in the CI seed, were on no teacher's timetable. Teacher conflict checks already counted those lessons through the subject assignments, so conflicts are unchanged. Test: `scheduling-workflows.integration.test.ts`, "materializeSchedule names the teachers assigned to the subject on each lesson". The mobile scenario `[teacher-v2.session.detail]` again uses a fixture lesson moved to now.
- **Guardian links cannot be removed.** `guardian-links` is command-only and no command ends or deletes a link, so a link made by mistake stays. As the plan's risk table says, add `remove-guardian-link` only when a product flow needs it. The guardian integration test no longer tears its link down for the same reason.
- **2026-11-30: entity filters are strict** (on `feat/phase-4-cleanup`). A list, one or count filter with a field the entity does not declare, an unknown operator, or either inside `$and` / `$or` / `$not` is refused with the standard validation error (422) instead of being stripped, which returned the list unfiltered. It ships with Phase 4 because released builds may send fields nobody audited; the current web and mobile clients were checked by running their suites against it. Code: `createQueryOptionsSchema` in `apps/api/src/lib/school-api/schemas/helpers.ts`; test: `apps/api/tests/message-delivery-filter.test.ts`. Each entity's top-level filter is a named OpenAPI schema (`<name>Query`) shared by its list, one and count routes; inlining it had grown `openapi.json` from 3.9 to 5.6 MB, now 4.1 MB. First catch: the HTTP seed looked up a message delivery by `schoolId` and `sourceKey`, neither declared, so the lookup had been returning an arbitrary delivery; both are real delivery fields and are now declared filters.
  - Audit (2026-11-30): every client suite (mobile `api`, `guardian_v2`, `teacher_v2`; the full web browser run) was run against a backend that logged undeclared filter fields instead of refusing them. Real columns that clients filter by are now declared: incidents `classGroupId`, `reporterId`; lesson sessions `startsAt`; staff members `accountKind`; student disciplinary actions `incidentId`; payments and student service enrollments `schoolId`. Fields that are not columns were client mistakes, each silently returning an unfiltered list until now, and are fixed in the clients: class subjects listed with `schoolId` (two web screens), the web import and screenshot test helpers adding `schoolId` to every filter, the web timetable test filtering lessons by `academicYearId`, and a web read scenario listing incidents by `studentId` (it now goes through the student's involvements).
- **2026-11-30: the shared attendance call follows the class's attendance mode** (on `feat/phase-4-cleanup`). Saving or submitting a daily call for a class that records per lesson, or a lesson call for a daily class, fails with `ATTENDANCE_MODE_MISMATCH`. Reading a call, and correcting, arriving or departing on an earlier one, stay open after a class changes mode. Test: `attendance-call.integration.test.ts`, "a class takes calls in its own attendance mode only". Decided strict ("daily means daily"), matching the web, which already treated lesson records in daily classes as history. What changed with it:
  - CI fixture: `ci-6a`, where the subject teacher takes lesson registers, is now per-lesson; `ci-6b` (homeroom) and the other classes stay daily. The HTTP seed takes a call in the other mode by switching the class for that call and back (`tooling/seeding/src/domains/attendance/adapters/http.ts`), so seeded history covers a class that changed mode; the in-process seed writes calls directly.
  - Teacher app (`feat/phase-4-cleanup` in `edaya_mobile`): in a daily-attendance class, a lesson with no submitted register shows "This class takes attendance once a day" instead of the roll call, and sends nothing (`attendanceDailyClassOnly`, `LiveSessionController.takesDailyAttendanceOnly`). A lesson register submitted earlier stays visible and correctable. The offline demo refuses the same calls (`ATTENDANCE_MODE_MISMATCH`), with a demo test.
