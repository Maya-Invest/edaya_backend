# Attendance model rebuild

Status: backend implemented (2026-11-29) with Option B and archive handling, including the shared call commands; web and mobile adaptation is the remaining step. Part of the [November 2026 architecture review](./backend-architecture-review-2026-11.md).

## Problem

Attendance has one business flow (take the roster, save a draft, submit, then handle late arrivals, early departures, corrections and justifications). The only real difference is what a call is attached to: a **lesson session** in session mode, or a **class daily attendance entry** in daily mode. The current model does not reflect that.

| Issue | Where |
| --- | --- |
| A record has three nullable anchors (`attendanceId`, `lessonSessionId`, `assessmentId`), with "exactly one" enforced only by a refinement rule | `domain-core/.../attendance-anchor.ts`, `attendance_records` |
| No `school_id` on records: every write resolves tenancy with one to three lookups | `attendance-record-school.ts`, `indirectTenant` config |
| No uniqueness on (student, occurrence): duplicate marks are possible | `attendance_records` indexes |
| `date` is copied onto every record from its occurrence | `attendance_records.date` |
| Two ID schemes for the same daily entry: `classGroupId:date` from staff and `daily:classGroupId:date` from teachers, which looks entries up by (class, date) to tolerate both | `scheduling.ts`, `teacher-corrections.ts` |
| Six write paths: `recordAttendance`, `recordDailyAttendance`, `recordLessonSessionAttendance`, `recordClassDailyAttendance`, plus the teacher call (`saveTeacherAttendanceDraft` / `submitTeacherAttendance`) | `scheduling.ts`, `teacher-corrections.ts` |
| The assessment anchor has no production writer, but access-scope SQL still reads it | `resource-access-scope.ts` |
| The daily entry (`attendances`) has no save or delete gate and is exempted in the config linter | `entity-config/scheduling/attendance.ts` |
| The names `attendance` (records) and `attendances` (entries) are easy to confuse | registry, repositories |

## Target model

Both options share these decisions:

- **One occurrence reference** for every call and record: `{ kind: 'lesson', lessonSessionId } | { kind: 'daily', classGroupId, date }`. This is the shape the teacher call already uses. One resolver turns it into a stable occurrence key (`lesson:<id>` / `daily:<classGroupId>:<yyyy-mm-dd>`), class group, school, start and end.
- **Records carry `school_id` and `class_group_id`**, so tenancy and roster checks need no lookups. They are unique on (school, occurrence, student).
- **The assessment anchor is dropped.**
- **One write command family.** Staff and teachers share the same call (draft, submit), arrival and departure, correction and justification commands. Permissions decide who may submit directly versus who must request a correction. The four staff record commands go.
- **Clearer names:** `AttendanceRecord` (public name `attendance-records`) and `DailyAttendanceEntry` (`daily-attendance-entries`). Old public names are removed in the client step.

### Option A: records point at the occurrence (smaller)

- `attendance_records`: `id, school_id, class_group_id, student_id, occurrence_kind, occurrence_id, occurred_on, status, justification…, unique(school_id, occurrence_kind, occurrence_id, student_id)`.
- `daily_attendance_entries`: `id = daily:<classGroupId>:<date>, school_id, class_group_id, date, unique(class_group_id, date)`.
- Call state (draft, submitted, version) stays in the teacher-corrections state store, keyed by occurrence key.

### Option B: a sheet per call (fuller)

- `attendance_sheets`: one per call: `id, school_id, class_group_id, kind, lesson_session_id?, date, status (draft|submitted), version, draft_entries, submitted_at/by, unique(lesson_session_id), unique(class_group_id, date) where kind = 'daily'`. The sheet *is* the class daily attendance entry in daily mode, and is attached to the session in session mode.
- `attendance_records`: `id, school_id, sheet_id, student_id, status, justification…, unique(sheet_id, student_id)`.
- Call state moves from the generic corrections store onto the sheet. Corrections and justifications still target record IDs.

**Recommendation: Option B.** It matches the flow exactly (same sheet lifecycle, different attachment), turns the hidden call state into a first-class, queryable entity, and gives reads one join path. Option A is about half the work but leaves the call lifecycle in a generic key/value store.

## Migration (both options)

One forward migration that preserves data. Record IDs are kept, so existing correction requests, justifications and notification history stay valid.

1. Merge daily entries per (class group, date) under the canonical `daily:` ID, and repoint their records.
2. Backfill `school_id`, `class_group_id` and the occurrence (or sheet) from the existing anchors.
3. Remove duplicate (occurrence, student) records, keeping the most recently updated, then add the unique constraint.
4. Option B: create sheets from submitted call state and from occurrences that have records; copy draft state from the corrections store.
5. Assessment-anchored records: see the open question below.

## Delivery

1. Domain and persistence: entities, schema, migration, repositories.
2. Service: occurrence resolver, unified commands, gates, notifications, correction workflow.
3. Read models and authorization SQL: student history, dashboards, directory, guardian home, access scopes, session history, guardian occurrence, subject enrollment.
4. API: registry and commands, deprecating the four staff commands; regenerate OpenAPI.
5. Seeding and fixtures.
6. Last: web and mobile clients, then remove the deprecated commands and old public names.

## Decisions

- **Model:** Option B, one sheet per call.
- **Rows that cannot move:** assessment-anchored, orphaned and duplicate records go to `attendance_records_archive` with an `archive_reason`, keeping their original columns.

## Implementation (backend)

| Area | Change |
| --- | --- |
| Domain | `AttendanceSheet` (`attendance-sheet.ts`) with kind, status, version, draft entries, roster, submission and history. Its ID is derived from the occurrence and validated. `AttendanceRecord` now carries `schoolId` and `sheetId`. `Attendance`, the anchor helpers and `resolveAttendanceRecordSchoolId` are removed. `attendanceSheetMatchesSourceKey` accepts legacy notification keys. |
| Persistence | Migration `0078_attendance_sheets.sql`, covered by `tests/migrations/attendance-sheets-cutover.integration.test.ts`. New indexes: unique (sheet, student), (school, student), (school, class, date) and unique lesson. Sheets get the directory-revision triggers. Access scopes route records through the sheet; subject scopes resolve lesson sheets through their lesson and daily sheets through their class. |
| Service | `capabilities/attendance/` holds the occurrence resolver, `startSheet`, legacy anchor translation and lesson-sheet invalidation. The teacher call (draft, submit, arrival, departure) and the four staff commands write through sheets. Sheets have save and delete gates, and marks a delete gate. Read models (history, dashboard, guardian home, session history, occurrence detail, subject-enrollment evidence, report attendance summary, notifications) read the sheet. |
| API | The `attendances` entity is replaced by read-only `attendance-sheets`. `attendance` records expose `schoolId` and `sheetId` instead of anchors and `date`. `recordAttendance` now requires `lessonSessionId`. History rows drop the `assessment` event kind. Call commands keep their state-shaped responses. |

## Shared call commands (backend, 2026-11-29)

Staff and teachers now use one command family. The call is named by its occurrence (`{ kind: 'lesson', lessonSessionId }` or `{ kind: 'daily', classGroupId, date }`).

| Command or query | Who | Input | Response |
| --- | --- | --- | --- |
| `get-attendance-call` | Staff and teachers with `ATTENDANCE_RECORD` for the occurrence | `{ occurrence }` | Roster, draft or official marks, per-mark state (same shape as the teacher query) |
| `save-attendance-draft`, `submit-attendance` | Same | `{ requestId, expectedVersion, occurrence, entries }` | The attendance sheet |
| `record-attendance-arrival` | Same | `{ requestId, recordId, expectedVersion, occurredAt }` | `{ version, record }` |
| `record-attendance-departure` | Same | Same as arrival | `{ version, departedAt }` |
| `correct-attendance-mark` | Staff with `ATTENDANCE_VALIDATE` for the class | `{ requestId, recordId, expectedVersion, status, notes?, reason? }` | `{ version, record }` |

- Permissions decide the path after submission: staff who validate attendance correct a mark directly (history action `staff_corrected`), and everyone else requests a correction. A pending request must be decided first (`CORRECTION_PENDING`).
- The teacher commands (`save-teacher-attendance-draft`, `submit-teacher-attendance`, `record-teacher-attendance-arrival`, `record-teacher-attendance-departure`), `get-teacher-attendance-call` and `teacher-daily-attendance-status` run the same code with their old inputs and responses.
- Code lives in `capabilities/attendance/`: `attendance-workflow.ts` (call, arrivals, departures, staff corrections, justifications) with an explicit `attendance` repository scope, `marks.ts` (the correction shared with approved requests), and `legacy-staff-marks.ts` (the four deprecated staff record commands, moved out of the scheduling workflow).

## Client step (remaining)

Tracked with the other client work in [client-alignment.md](./client-alignment.md).

1. Web and mobile: read `attendance-sheets` instead of `attendances`, and read record dates and lessons through the sheet.
2. Mobile and web: switch to the shared call commands and `get-attendance-call`. Seeding: replace the four staff record commands with `submit-attendance`.
3. Remove the teacher-named commands and queries, and `recordAttendance`, `recordDailyAttendance`, `recordLessonSessionAttendance` and `recordClassDailyAttendance` (delete `legacy-staff-marks.ts`), once no client calls them.
4. Rename the public `attendance` entity to `attendance-records`.
