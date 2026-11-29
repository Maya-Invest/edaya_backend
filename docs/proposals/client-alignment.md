# Client alignment (web and mobile)

What `edaya_frontend` and `edaya_mobile` must change to match the reworked backend, and what the backend removes once they have. This is a living checklist: add to it whenever a backend change needs client work, and tick items off in the client PRs.

Status as of 2026-11-29: the backend changes below are in place; no client work has started.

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

## Attendance

Details and command shapes are in [attendance-model-rebuild.md](./attendance-model-rebuild.md#client-step-remaining).

- [ ] Web and mobile read `attendance-sheets` instead of `attendances`, and read record dates and lessons through the sheet.
- [ ] Mobile and web use the shared call commands (`get-attendance-call`, `save-attendance-draft`, `submit-attendance`, `record-attendance-arrival`, `record-attendance-departure`). Staff corrections use `correct-attendance-mark`.
- [ ] Seeding (backend repo, `tooling/seeding`) replaces the four staff record commands with `submit-attendance`.

## After the clients ship

Backend clean-up, once no client calls the old surface:

- [ ] Remove the teacher-named attendance commands and queries (`save-teacher-attendance-draft`, `submit-teacher-attendance`, `record-teacher-attendance-arrival`, `record-teacher-attendance-departure`, `get-teacher-attendance-call` and the `teacher-daily-attendance-status` route).
- [ ] Remove `record-attendance`, `record-daily-attendance`, `record-lesson-session-attendance`, `record-class-daily-attendance` and `capabilities/attendance/legacy-staff-marks.ts`.
- [ ] Rename the public `attendance` entity to `attendance-records`.

## Still to decide

The remaining generic-write entities are listed in [backend-architecture-review-2026-11.md](./backend-architecture-review-2026-11.md#generic-crud-decisions-needed-41). Any further switch to command-only adds rows here.
