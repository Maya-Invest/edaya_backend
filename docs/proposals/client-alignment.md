# Client alignment (web and mobile)

What `edaya_frontend` and `edaya_mobile` must change to match the reworked backend, and what the backend removes once they have. This is a living checklist: add to it whenever a backend change needs client work, and tick items off in the client PRs.

Status as of 2026-11-29: the backend changes below are in place; no client work has started. The phased plan is in [client-alignment-plan.md](./client-alignment-plan.md).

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

- [ ] `src/lib/api/mutations/evaluation.mutations.ts` (edit): `client.entities.assessments.save` → `client.commands.updateAssessment` with the changed fields only (drop the read-modify-write of the whole entity).
- [ ] `src/routes/(app)/classes/[classId]/evaluations/evaluations-page.svelte.ts`: edit → `updateAssessment`; delete → `removeAssessment`.
- [ ] `src/routes/(app)/school/events/lib/incident-detail-mutations.ts`: edit → `updateIncident` (no `updatedAt`; the server sets it); delete → `removeIncident`.
- [ ] `src/routes/(app)/configuration/other/discipline/discipline-page.svelte.ts`: delete → `removeDisciplinaryAction`.
- [ ] `src/lib/api/mutations/planning.mutations.ts`: after `rescheduleOccurrence`, replace `lessonSessions.save(buildLessonSessionSavePayload(...))` with `updateLessonSession({ lessonSessionId, displayLabel, classSubjectId })`. Retire `src/lib/api/lesson-session-save-payload.ts`; notes go through the logbook.
- [ ] `src/lib/school/delete-class-group-cleanup.ts`: remove the lesson-session, assessment and attendance deletes. A class group can only be deleted when it has no class subjects (class subjects cannot be deleted), and lessons and assessments always belong to a class subject, so those lists are empty whenever the final delete can succeed. The attendance deletes already fail: attendance has been command-only since the attendance rebuild. Update `tests/lib/school/delete-class-group-cleanup.test.ts` to match.
- [ ] Integration tests: `tests/integration/support/catalog-workflows.ts` waits on `/entities/assessments/save` and `/entities/assessments/delete`; wait on the command routes instead. `tests/integration/setup/journey-api.ts` creates lessons with `/core/entities/lesson-sessions/save`; create them through the timetable (schedules plus generation) or a backend-side fixture.

### Mobile (`edaya_mobile`)

No production code writes these entities generically. Tests do:

- [ ] `apps/teacher/test/integration/teacher_workflows_integration_test.dart`: lesson fixtures (`lessonSessions.save`), an incident (`incidents.save`) and an involvement (`studentIncidentInvolvements.save`). Use `record-incident` and `add-student-involvement`, and create lessons through the timetable.
- [ ] `tooling/integration_tests/test/teacher_portal_integration_test.dart`: lesson fixture (`lessonSessions.save`).
- [ ] `packages/edaya_shared/test/offline_demo_test.dart`: copies demo lessons with `lessonSessions.save`; check whether the offline demo client still exposes `save` after regeneration.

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

- [ ] `src/lib/api/mutations/profile-photo.mutations.ts`: teacher branch → `updateTeacherProfile({ teacherId, photoUrl })`.
- [ ] `src/routes/(app)/school/teachers/lib/teacher-detail-mutations.ts`: profile save → `updateTeacherProfile` (changed fields only); status save → `updateTeacherStatus`; delete → `removeTeacher`; assignment save/delete → `assignTeacher` / `removeTeacherAssignment`.
- [ ] `src/routes/(app)/configuration/tools/teacher-assignments/lib/teacher-assignments-mutations.ts`: `assignTeacher` / `removeTeacherAssignment`.
- [ ] `src/lib/api/mutations/staff-assignments.mutations.ts`: replace the `staffAssignments.save` fallback with `assignStaff`; delete → `removeStaffAssignment`.
- [ ] `src/routes/(app)/configuration/structure/classes/classes-page.svelte.ts`: staff assignment save/delete → `assignStaff` (or the scoped command) / `removeStaffAssignment`.
- [ ] `src/routes/(app)/school/staff/lib/staff-detail-mutations.ts`: delete → `removeStaffMember`.
- [ ] `src/routes/(app)/school/guardians/lib/guardian-detail-mutations.ts`: delete → `removeGuardian`.
- [ ] `src/lib/api/mutations/academic.mutations.ts`: class delete → `removeClassGroup`.
- [ ] `src/lib/school/delete-class-group-cleanup.ts`: the teacher- and staff-assignment deletes → `removeTeacherAssignment` / `removeStaffAssignment` (or drop the pre-clean-up and let `removeClassGroup` report what blocks it).
- [ ] `src/routes/(app)/school/announcements/lib/announcement-detail-mutations.ts`: edit → `updateAnnouncement`; target delete → `removeAnnouncementTarget`; delete → `removeAnnouncement`.
- [ ] Integration tests that wait on or call the removed routes: `tests/integration/permission-profiles-browser.ts` (`staff-members/delete`), `tests/integration/setup/journey-context.ts` (`announcement-targets/delete`), `tests/integration/setup/journey-api.ts` (`teachers/save`, `teacher-assignments/save`, `staff-members/save`), `tests/integration/support/secondary-accounts.ts` and `tests/integration/support/assignment-workflows.ts` (`teacher-assignments/save` and `/delete`).

### Mobile

- [ ] `apps/teacher/test/integration/teacher_workflows_integration_test.dart`: creates a class (`classGroups.save`) and a teacher assignment (`teacherAssignments.save`); use `create-class-group` and `assign-teacher`.
- [ ] `apps/guardian/test/integration/guardian_features_integration_test.dart`: tears down with `guardianLinks.delete`; no command deletes links, so isolate the fixture instead (or end the link with `update-guardian-student-link`).

### Backend (done)

- Seeding over HTTP now uses `assign-teacher` for teacher assignments and `update-teacher-profile` for teacher photos.

## Attendance

Details and command shapes are in [attendance-model-rebuild.md](./attendance-model-rebuild.md#client-step-remaining). Contract changes since the clients' current generated code: `attendances` is gone (read `attendance-sheets`); an `attendance` record has `schoolId` and `sheetId` instead of `date`, `lessonSessionId`, `assessmentId` and `attendanceId`; assessment-anchored attendance no longer exists; `record-attendance` requires `lessonSessionId`.

### Web

Reads (join records to their sheet for the date and lesson):

- [ ] `src/lib/api/attendance-data.ts`: `entities.attendances.get` / `.list` → `entities.attendanceSheets`; record filters by `attendanceId`/`date` → by `sheetId`.
- [ ] `src/lib/api/session-detail-data.ts`: records by `lessonSessionId` → the lesson sheet (`lesson:<lessonSessionId>`); drop the `assessmentId` branch.
- [ ] `src/lib/api/student-drawer-data.ts`: drop `assessmentIds`; lessons through sheets; `entities.attendances.list` → `attendanceSheets`.
- [ ] `src/lib/api/school-life-data.ts`, `src/lib/api/people-data.ts`: record filters by `lessonSessionId` → `sheetId`.
- [ ] `src/lib/smart-components/attendance-review/attendance-review-state.svelte.ts`: record `date`/lesson now come from the sheet. `reviewAttendanceJustification` is unchanged.

Writes (staff currently use the four deprecated record commands):

- [ ] `src/routes/(app)/classes/[classId]/timetable/[id]/(tabs)/attendance/session-attendance-tab.svelte.ts` (`recordAttendance`, `recordLessonSessionAttendance`) and `src/routes/(app)/classes/[classId]/attendance/attendance-page.svelte.ts` and `[[id]]/attendance-day-detail.svelte.ts` (`recordClassDailyAttendance`, `recordDailyAttendance`): load with `getAttendanceCall({ occurrence })`, then `saveAttendanceDraft` / `submitAttendance` with `{ requestId, expectedVersion, occurrence, entries }`. After submission, staff with `ATTENDANCE_VALIDATE` change one mark with `correctAttendanceMark`; other staff request a correction.
- [ ] `src/routes/(app)/school/students/[[id]]/(tabs)/attendance/student-attendance-tab.svelte.ts` (`recordDailyAttendance` for one pupil): `correctAttendanceMark` on the existing record, or the class daily call when no sheet exists yet.
- [ ] `src/lib/school/delete-class-group-cleanup.ts`: remove the `attendances` reads and deletes (see the generic-writes section).

### Mobile

- [ ] Teacher app, `apps/teacher/lib/features/session/live_session_controller.dart` and `apps/teacher/lib/features/classes/daily_attendance_page.dart`: `get-teacher-attendance-call` → `get-attendance-call` with `{ occurrence }` instead of `{ anchor }`; `save-teacher-attendance-draft` / `submit-teacher-attendance` → `save-attendance-draft` / `submit-attendance` (same body with `occurrence`); `record-teacher-attendance-arrival` / `-departure` → `record-attendance-arrival` / `-departure`, whose responses are `{ version, record }` and `{ version, departedAt }` rather than the call state, so refresh the call after them.
- [ ] Offline outbox, `packages/edaya_shared/lib/src/offline/teacher_outbox_sync.dart` and `teacher_outbox_models.dart`: queued entries are stored with the old command names and `anchor` bodies. On upgrade, rewrite pending entries to the new names and `occurrence`, keeping their request ids so a replay is still idempotent. The backend keeps the old names until devices have drained (see the release order).
- [ ] Demo client, `packages/edaya_shared/lib/src/demo/demo_teaching.dart`: answer the new command and query names.
- [ ] Guardian app, `apps/guardian/lib/features/calendar/session_detail_controller.dart` and `packages/edaya_shared/lib/src/api/attendance_data.dart`: records no longer carry `date` or `lessonSessionId`; read the sheet (`attendance-sheets`) for the date and lesson. Until the plan's clean-up gate, the backend keeps serving deprecated `date` and `lessonSessionId` on records and accepts a `lessonSessionId` filter, so released builds keep working; new code must not rely on them.
- [ ] Teacher home keeps `getTeacherDailyAttendanceStatus`; there is no shared replacement and none is planned.

### Seeding (backend)

- [x] `tooling/seeding` no longer calls the four staff record commands: HTTP seeding uses `get-attendance-call` + `submit-attendance`, and the in-process installer writes submitted sheets directly (2026-11-29).

## After the clients ship

Backend clean-up, once no client calls the old surface:

- [ ] Remove the teacher-named attendance commands and query (`save-teacher-attendance-draft`, `submit-teacher-attendance`, `record-teacher-attendance-arrival`, `record-teacher-attendance-departure`, `get-teacher-attendance-call`) once supported mobile versions no longer send them, including from offline outboxes. Keep the `teacher-daily-attendance-status` route: the teacher home uses it.
- [ ] Remove `record-attendance`, `record-daily-attendance`, `record-lesson-session-attendance`, `record-class-daily-attendance` and `capabilities/attendance/legacy-staff-marks.ts`.
- [ ] Remove the attendance read compatibility (`capabilities/attendance/legacy-record-view.ts`, its use in the API entity operations, and the deprecated `lessonSessionId` filter and `date` / `lessonSessionId` record fields).
- [ ] Rename the public `attendance` entity to `attendance-records`.

## Still to decide

Nothing pending. The twelve entities that keep generic writes are listed above; switching any of them later adds rows here.
