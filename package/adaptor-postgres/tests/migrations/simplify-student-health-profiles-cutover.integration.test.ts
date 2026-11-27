import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { PGlite } from '@electric-sql/pglite'
import { expect, test } from 'bun:test'
import { migrationDirectory } from '../support/authorization-database'

test('student health profile cutover drops clinical columns, normalizes allergies to text, deletes health attachments and revokes service grants', async () => {
  const db = new PGlite()
  const cutover = '0073_simplify_student_health_profiles.sql'
  const migrate = (name: string) => db.exec(readFileSync(join(migrationDirectory, name), 'utf8'))

  try {
    for (const file of readdirSync(migrationDirectory).filter(name => name.endsWith('.sql') && name < cutover).sort()) {
      await migrate(file)
    }

    await db.exec(`
      INSERT INTO schools (id, name, short_name, time_zone, created_at)
      VALUES ('sch-1', 'School', 'SCH', 'UTC', now());

      INSERT INTO academic_years (id, school_id, name, short_name, start_date, end_date, status, created_at)
      VALUES ('yr-1', 'sch-1', '2026-2027', '26-27', '2026-09-01', '2027-06-30', 'published', now());

      INSERT INTO students (id, identifier, school_id, first_name, last_name, status, created_at)
      VALUES
        ('stu-1', 'STU-1', 'sch-1', 'Kofi', 'Mensah', 'active', now()),
        ('stu-2', 'STU-2', 'sch-1', 'Awa', 'Kone', 'active', now()),
        ('stu-3', 'STU-3', 'sch-1', 'Yao', 'Kouassi', 'active', now());

      INSERT INTO staff_members (id, identifier, school_id, first_name, last_name, name, short_name, account_kind, service_id, is_active, created_at)
      VALUES
        ('staff-human', 'STF-1', 'sch-1', 'Nadia', 'Bamba', null, null, 'human', null, true, now()),
        ('staff-service', null, 'sch-1', 'Sync', 'Service', 'Sync Service', 'Sync', 'service', 'sync-svc', true, now());

      INSERT INTO student_health_profiles (
        id, school_id, student_id, blood_type, allergies, medical_conditions, medications, clinical_notes, emergency_protocols, last_visit, created_at, updated_at
      )
      VALUES
        ('hp-string', 'sch-1', 'stu-1', 'A+', '"Peanuts"'::jsonb, '"Asthma"'::jsonb, 'EpiPen', 'Keep in office', 'Call parent first', now(), now(), now()),
        ('hp-array', 'sch-1', 'stu-2', 'O-', '["Pollen", "Dust"]'::jsonb, null, null, 'Seasonal', 'Keep indoors', null, now(), now()),
        ('hp-null', 'sch-1', 'stu-3', 'B+', null, null, null, null, 'Call emergency contact', null, now(), now());

      INSERT INTO attachments (id, school_id, owner_kind, owner_id, purpose, file_name, storage_key, status, created_at)
      VALUES
        ('att-health', 'sch-1', 'student_health_profile', 'hp-string', 'general', 'plan.pdf', 'health/plan.pdf', 'ready', now()),
        ('att-student', 'sch-1', 'student', 'stu-1', 'general', 'card.pdf', 'students/card.pdf', 'ready', now());

      INSERT INTO staff_permission_assignments (
        id, staff_id, school_id, academic_year_id, permission, scopes, status, created_at, updated_at
      )
      VALUES
        ('spa-svc-read', 'staff-service', 'sch-1', 'yr-1', 'STUDENT_HEALTH_READ', '[{"kind":"all","grain":"student"}]'::jsonb, 'active', now(), now()),
        ('spa-svc-update', 'staff-service', 'sch-1', 'yr-1', 'STUDENT_HEALTH_UPDATE', '[{"kind":"all","grain":"student"}]'::jsonb, 'active', now(), now()),
        ('spa-svc-student', 'staff-service', 'sch-1', 'yr-1', 'STUDENT_READ', '[{"kind":"all","grain":"student"}]'::jsonb, 'active', now(), now()),
        ('spa-human-read', 'staff-human', 'sch-1', 'yr-1', 'STUDENT_HEALTH_READ', '[{"kind":"all","grain":"student"}]'::jsonb, 'active', now(), now()),
        ('spa-human-update', 'staff-human', 'sch-1', 'yr-1', 'STUDENT_HEALTH_UPDATE', '[{"kind":"all","grain":"student"}]'::jsonb, 'active', now(), now());

      INSERT INTO staff_manual_permission_assignments (
        id, school_id, staff_id, academic_year_id, permission, custom_scopes, use_default_scopes, status, created_at, updated_at
      )
      VALUES
        ('smpa-svc-read', 'sch-1', 'staff-service', 'yr-1', 'STUDENT_HEALTH_READ', '[{"kind":"all","grain":"student"}]'::jsonb, false, 'active', now(), now()),
        ('smpa-svc-update', 'sch-1', 'staff-service', 'yr-1', 'STUDENT_HEALTH_UPDATE', '[{"kind":"all","grain":"student"}]'::jsonb, false, 'active', now(), now()),
        ('smpa-svc-student', 'sch-1', 'staff-service', 'yr-1', 'STUDENT_READ', '[{"kind":"all","grain":"student"}]'::jsonb, false, 'active', now(), now()),
        ('smpa-human-read', 'sch-1', 'staff-human', 'yr-1', 'STUDENT_HEALTH_READ', '[{"kind":"all","grain":"student"}]'::jsonb, false, 'active', now(), now());
    `)

    await migrate(cutover)

    const columns = await db.query<{ column_name: string, data_type: string }>(`
      SELECT column_name, data_type
      FROM information_schema.columns
      WHERE table_schema = 'public' AND table_name = 'student_health_profiles'
      ORDER BY column_name
    `)
    const columnTypes = new Map(columns.rows.map(row => [row.column_name, row.data_type]))
    expect(columnTypes.get('medical_conditions')).toBeUndefined()
    expect(columnTypes.get('medications')).toBeUndefined()
    expect(columnTypes.get('clinical_notes')).toBeUndefined()
    expect(columnTypes.get('last_visit')).toBeUndefined()
    expect(columnTypes.get('allergies')).toBe('text')
    expect(columnTypes.get('blood_type')).toBe('text')
    expect(columnTypes.get('emergency_protocols')).toBe('text')

    const profiles = await db.query<{ id: string, blood_type: string | null, allergies: string | null, emergency_protocols: string | null }>(`
      SELECT id, blood_type, allergies, emergency_protocols
      FROM student_health_profiles
      ORDER BY id
    `)
    expect(profiles.rows).toEqual([
      { id: 'hp-array', blood_type: 'O-', allergies: '["Pollen", "Dust"]', emergency_protocols: 'Keep indoors' },
      { id: 'hp-null', blood_type: 'B+', allergies: null, emergency_protocols: 'Call emergency contact' },
      { id: 'hp-string', blood_type: 'A+', allergies: 'Peanuts', emergency_protocols: 'Call parent first' },
    ])

    const remainingAttachments = await db.query<{ id: string }>('SELECT id FROM attachments ORDER BY id')
    expect(remainingAttachments.rows.map(row => row.id)).toEqual(['att-student'])

    const remainingAssignments = await db.query<{ id: string }>('SELECT id FROM staff_permission_assignments ORDER BY id')
    expect(remainingAssignments.rows.map(row => row.id)).toEqual(['spa-human-read', 'spa-human-update', 'spa-svc-student'])

    const remainingManualAssignments = await db.query<{ id: string }>('SELECT id FROM staff_manual_permission_assignments ORDER BY id')
    expect(remainingManualAssignments.rows.map(row => row.id)).toEqual(['smpa-human-read', 'smpa-svc-student'])
  }
  finally {
    await db.close()
  }
}, 60_000)
