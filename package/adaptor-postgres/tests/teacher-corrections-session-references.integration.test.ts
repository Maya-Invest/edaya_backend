import { PGlite } from '@electric-sql/pglite'
import { expect, test } from 'bun:test'
import { drizzle } from 'drizzle-orm/pglite'
import { PostgresTeacherCorrections } from '../src/stores/teacher-corrections-store'

test('protects logbook history and attendance drafts by exact school and session reference', async () => {
  const db = new PGlite()
  try {
    await db.exec(`
      CREATE TABLE teacher_workflow_states (school_id text, workflow text, target_id text, payload jsonb);
      CREATE TABLE teacher_corrections (school_id text, workflow text, target_id text);
      CREATE TABLE attendance_sheets (school_id text, lesson_session_id text, status text, draft_entries jsonb, history jsonb);
      INSERT INTO teacher_workflow_states VALUES
        ('school', 'logbook', 'validated', '{}'),
        ('other', 'logbook', 'foreign', '{}');
      -- A draft with entries protects its lesson; an empty, never-used draft does not.
      INSERT INTO attendance_sheets VALUES
        ('school', 'draft', 'draft', '[{"studentId":"student"}]', '[]'),
        ('school', 'roster-only', 'draft', '[]', '[]'),
        ('school', null, 'submitted', '[]', '[]');
      INSERT INTO teacher_corrections VALUES
        ('school', 'logbook', 'history-only'),
        ('other', 'logbook', 'foreign-history'),
        ('school', 'attendance', 'unrelated');
    `)
    const store = new PostgresTeacherCorrections(drizzle(db))
    expect((await store.referencedLessonSessionIds('school', ['validated', 'draft', 'history-only', 'foreign', 'foreign-history', 'unrelated', 'roster-only'])).sort()).toEqual(['draft', 'history-only', 'validated'])
    expect(await store.referencedLessonSessionIds('school', [])).toEqual([])
    expect(await store.referencedLessonSessionIds('school', ['vali', 'draft-other'])).toEqual([])
  }
  finally { await db.close() }
}, 30000)
