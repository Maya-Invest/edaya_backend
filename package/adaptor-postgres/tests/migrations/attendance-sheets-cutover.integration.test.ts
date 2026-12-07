import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { PGlite } from '@electric-sql/pglite'
import { expect, test } from 'bun:test'
import { migrationDirectory } from '../support/authorization-database'

const cutover = '0078_attendance_sheets.sql'

function state(targetId: string, version: number, locked: boolean, entries: unknown[], roster: string[], history: unknown[] = []) {
  return JSON.stringify({ schoolId: 'sch-1', workflow: 'attendance', targetId, version, locked, payload: { entries, rosterStudentIds: roster }, history })
}

test('attendance sheets cutover lifts calls onto sheets, repoints records and archives what cannot move', async () => {
  const db = new PGlite()
  const migrate = (name: string) => db.exec(readFileSync(join(migrationDirectory, name), 'utf8'))
  try {
    for (const file of readdirSync(migrationDirectory).filter(name => name.endsWith('.sql') && name < cutover).sort())
      await migrate(file)

    await db.exec(`
      INSERT INTO schools (id, name, short_name, time_zone, created_at) VALUES ('sch-1', 'School', 'SCH', 'UTC', now());
      INSERT INTO academic_years (id, school_id, name, short_name, start_date, end_date, status, created_at)
      VALUES ('yr-1', 'sch-1', '2026-2027', '26-27', '2026-09-01', '2027-06-30', 'published', now());
      INSERT INTO grade_levels (id, school_id, name, short_name, order_val, created_at) VALUES ('gl-1', 'sch-1', 'Grade 6', '6e', 1, now());
      INSERT INTO class_groups (id, school_id, grade_level_id, academic_year_id, name, short_name, created_at)
      VALUES ('cg-1', 'sch-1', 'gl-1', 'yr-1', '6e A', '6A', now()), ('cg-2', 'sch-1', 'gl-1', 'yr-1', 'CP A', 'CPA', now());
      INSERT INTO students (id, identifier, school_id, first_name, last_name, status, created_at)
      VALUES ('stu-1', 'STU-1', 'sch-1', 'Kofi', 'Mensah', 'active', now()), ('stu-2', 'STU-2', 'sch-1', 'Awa', 'Kone', 'active', now());
      INSERT INTO lesson_sessions (id, school_id, class_group_id, class_subject_id, status, is_exception, starts_at, ends_at, calendar_date, display_label, created_at)
      VALUES
        ('ls-1', 'sch-1', 'cg-1', 'cs-1', 'completed', false, '2026-09-14T08:00:00Z', '2026-09-14T09:00:00Z', '2026-09-14', 'Math', '2026-09-01'),
        ('ls-2', 'sch-1', 'cg-1', 'cs-1', 'pending', false, '2026-09-15T08:00:00Z', '2026-09-15T09:00:00Z', '2026-09-15', 'Math', '2026-09-01');

      -- Daily entries under both legacy ID schemes.
      INSERT INTO attendances (id, school_id, class_group_id, starts_at, ends_at, display_label, created_at)
      VALUES
        ('cg-2:2026-09-14', 'sch-1', 'cg-2', '2026-09-14T00:00:00Z', '2026-09-15T00:00:00Z', 'Daily attendance', '2026-09-14T07:00:00Z'),
        ('daily:cg-2:2026-09-15', 'sch-1', 'cg-2', '2026-09-15T00:00:00Z', '2026-09-16T00:00:00Z', '2026-09-15', '2026-09-15T07:00:00Z');

      INSERT INTO attendance_records (id, student_id, attendance_id, lesson_session_id, assessment_id, date, status, justification_status, created_by, created_at, updated_at)
      VALUES
        ('r-lesson-1', 'stu-1', null, 'ls-1', null, '2026-09-14', 'present', 'none', 'staff-1', '2026-09-14T08:05:00Z', '2026-09-14T08:05:00Z'),
        ('r-lesson-1-old', 'stu-1', null, 'ls-1', null, '2026-09-14', 'absent', 'none', 'staff-1', '2026-09-14T08:01:00Z', '2026-09-14T08:01:00Z'),
        ('r-lesson-2', 'stu-2', null, 'ls-1', null, '2026-09-14', 'absent', 'none', 'staff-1', '2026-09-14T08:05:00Z', '2026-09-14T08:05:00Z'),
        ('r-daily-staff', 'stu-1', 'cg-2:2026-09-14', null, null, '2026-09-14', 'present', 'none', 'staff-2', '2026-09-14T07:30:00Z', '2026-09-14T07:30:00Z'),
        ('r-daily-teacher', 'stu-2', 'daily:cg-2:2026-09-15', null, null, '2026-09-15', 'late', 'none', 'teacher-1', '2026-09-15T07:30:00Z', '2026-09-15T07:30:00Z'),
        ('r-assessment', 'stu-1', null, null, 'exam-1', '2026-09-20', 'absent', 'none', null, now(), now()),
        ('r-orphan', 'stu-2', 'missing-entry', null, null, '2026-09-21', 'absent', 'none', null, now(), now());

      INSERT INTO teacher_workflow_states (school_id, workflow, target_id, payload) VALUES
        ('sch-1', 'attendance', 'daily:cg-2:2026-09-15', '${state('daily:cg-2:2026-09-15', 2, true, [{ studentId: 'stu-2', status: 'late' }], ['stu-2'], [{ at: '2026-09-15T07:31:00.000Z', subjectId: 'subject-teacher-1', action: 'submitted', payload: {} }])}'),
        ('sch-1', 'attendance', 'daily:cg-2:2026-09-16', '${state('daily:cg-2:2026-09-16', 1, false, [{ studentId: 'stu-1', status: 'absent' }], [])}'),
        ('sch-1', 'attendance', 'lesson:ls-2', '${state('lesson:ls-2', 3, false, [{ studentId: 'stu-1', status: 'present' }], [])}'),
        ('sch-1', 'attendance', 'r-lesson-2', '${state('r-lesson-2', 1, true, [], [])}');
    `)

    await migrate(cutover)

    const sheets = (await db.query<Record<string, unknown>>(`SELECT id, kind, class_group_id, lesson_session_id, to_char(date, 'YYYY-MM-DD') AS day, status, version, draft_entries, submitted_by FROM attendance_sheets ORDER BY id`)).rows
    expect(sheets).toEqual([
      { id: 'daily:cg-2:2026-09-14', kind: 'daily', class_group_id: 'cg-2', lesson_session_id: null, day: '2026-09-14', status: 'submitted', version: 0, draft_entries: [], submitted_by: 'staff-2' },
      { id: 'daily:cg-2:2026-09-15', kind: 'daily', class_group_id: 'cg-2', lesson_session_id: null, day: '2026-09-15', status: 'submitted', version: 2, draft_entries: [{ studentId: 'stu-2', status: 'late' }], submitted_by: 'teacher-1' },
      { id: 'daily:cg-2:2026-09-16', kind: 'daily', class_group_id: 'cg-2', lesson_session_id: null, day: '2026-09-16', status: 'draft', version: 1, draft_entries: [{ studentId: 'stu-1', status: 'absent' }], submitted_by: null },
      { id: 'lesson:ls-1', kind: 'lesson', class_group_id: 'cg-1', lesson_session_id: 'ls-1', day: '2026-09-14', status: 'submitted', version: 0, draft_entries: [], submitted_by: 'staff-1' },
      { id: 'lesson:ls-2', kind: 'lesson', class_group_id: 'cg-1', lesson_session_id: 'ls-2', day: '2026-09-15', status: 'draft', version: 3, draft_entries: [{ studentId: 'stu-1', status: 'present' }], submitted_by: null },
    ])

    const records = (await db.query<Record<string, unknown>>(`SELECT id, school_id, sheet_id, status FROM attendance_records ORDER BY id`)).rows
    expect(records).toEqual([
      { id: 'r-daily-staff', school_id: 'sch-1', sheet_id: 'daily:cg-2:2026-09-14', status: 'present' },
      { id: 'r-daily-teacher', school_id: 'sch-1', sheet_id: 'daily:cg-2:2026-09-15', status: 'late' },
      { id: 'r-lesson-1', school_id: 'sch-1', sheet_id: 'lesson:ls-1', status: 'present' },
      { id: 'r-lesson-2', school_id: 'sch-1', sheet_id: 'lesson:ls-1', status: 'absent' },
    ])

    const archived = (await db.query<Record<string, unknown>>(`SELECT id, archive_reason FROM attendance_records_archive ORDER BY id`)).rows
    expect(archived).toEqual([
      { id: 'r-assessment', archive_reason: 'assessment_anchor' },
      { id: 'r-lesson-1-old', archive_reason: 'duplicate' },
      { id: 'r-orphan', archive_reason: 'orphaned' },
    ])

    // Call state moved; per-record correction state stays.
    const states = (await db.query<{ target_id: string }>(`SELECT target_id FROM teacher_workflow_states WHERE workflow = 'attendance' ORDER BY target_id`)).rows
    expect(states.map(row => row.target_id)).toEqual(['r-lesson-2'])

    expect((await db.query(`SELECT to_regclass('public.attendances') AS name`)).rows).toEqual([{ name: null }])
    await expect(db.exec(`INSERT INTO attendance_records (id, school_id, sheet_id, student_id, status, justification_status, created_at, updated_at)
      VALUES ('dup', 'sch-1', 'lesson:ls-1', 'stu-1', 'present', 'none', now(), now())`)).rejects.toThrow()
  }
  finally {
    await db.close()
  }
}, 120_000)
