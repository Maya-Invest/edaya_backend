import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { EVENT_NOTIFICATION_TEMPLATE_KEYS, NOTIFICATION_TEMPLATE_SQL_COLUMNS } from '@edaya/core'
import { PGlite } from '@electric-sql/pglite'
import { expect, test } from 'bun:test'
import { migrationDirectory } from '../support/authorization-database'

test('remove-activities cutover drops activity schema and cleans referencing and RBAC rows', async () => {
  const db = new PGlite()
  const cutover = '0069_remove_activities.sql'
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

      INSERT INTO grade_levels (id, school_id, name, short_name, order_val, created_at)
      VALUES ('gl-1', 'sch-1', 'Grade 6', '6e', 1, now());

      INSERT INTO class_groups (id, school_id, grade_level_id, academic_year_id, name, short_name, created_at)
      VALUES ('cg-1', 'sch-1', 'gl-1', 'yr-1', '6e A', '6A', now());

      INSERT INTO staff_members (id, identifier, school_id, first_name, last_name, is_active, created_at)
      VALUES ('st-1', 'ST-1', 'sch-1', 'Awa', 'Kone', true, now());

      INSERT INTO students (id, identifier, school_id, first_name, last_name, status, created_at)
      VALUES ('stu-1', 'STU-1', 'sch-1', 'Kofi', 'Mensah', 'active', now());

      INSERT INTO activities (id, school_id, name, short_name, category, coach, schedule, participants, capacity, description, start_date, end_date, created_at)
      VALUES ('act-1', 'sch-1', 'Chess Club', 'Chess', 'arts', 'Coach', 'Friday', 1, 20, 'Chess', '2026-09-01', '2027-06-30', now());

      INSERT INTO activity_enrollments (id, activity_id, student_id, status, created_at)
      VALUES ('ae-1', 'act-1', 'stu-1', 'approved', now());

      INSERT INTO class_activity_enrollments (id, activity_id, class_group_id, created_at)
      VALUES ('cae-1', 'act-1', 'cg-1', now());

      INSERT INTO schedules (id, school_id, class_group_id, schedule_kind, class_subject_id, activity_id, title, is_recurring, start_time, end_time, created_at)
      VALUES
        ('sched-lesson', 'sch-1', 'cg-1', 'lesson', 'cs-1', null, 'Math', true, '08:00', '09:00', now()),
        ('sched-activity', 'sch-1', 'cg-1', 'activity', null, 'act-1', 'Chess', true, '15:00', '16:00', now());

      INSERT INTO lesson_sessions (id, school_id, class_group_id, class_subject_id, status, is_exception, starts_at, ends_at, calendar_date, display_label, created_at)
      VALUES ('ls-1', 'sch-1', 'cg-1', 'cs-1', 'pending', false, '2026-09-14T08:00:00Z', '2026-09-14T09:00:00Z', '2026-09-14', 'Math', now());

      INSERT INTO activity_sessions (id, school_id, class_group_id, activity_id, schedule_id, status, is_exception, starts_at, ends_at, calendar_date, display_label, created_at)
      VALUES ('as-1', 'sch-1', 'cg-1', 'act-1', 'sched-activity', 'pending', false, '2026-09-14T15:00:00Z', '2026-09-14T16:00:00Z', '2026-09-14', 'Chess', now());

      INSERT INTO attendance_records (id, student_id, lesson_session_id, activity_session_id, date, status, justification_status, created_at, updated_at)
      VALUES
        ('att-lesson', 'stu-1', 'ls-1', null, '2026-09-14', 'present', 'none', now(), now()),
        ('att-activity', 'stu-1', null, 'as-1', '2026-09-14', 'absent', 'none', now(), now());

      INSERT INTO staff_assignments (id, staff_id, academic_year_id, role, permissions, class_group_id, activity_session_id, created_at)
      VALUES
        ('sa-class', 'st-1', 'yr-1', 'Lead', '["ATTENDANCE_READ","ACTIVITY_READ","ACTIVITY_MANAGE"]'::jsonb, 'cg-1', null, now()),
        ('sa-activity', 'st-1', 'yr-1', 'Coach', '["ACTIVITY_MANAGE"]'::jsonb, null, 'as-1', now());

      INSERT INTO resources (id, school_id, name, short_name, kind, created_at)
      VALUES ('res-1', 'sch-1', 'Room 101', 'R101', 'location', now());

      INSERT INTO resource_assignments (id, resource_id, class_group_id, activity_session_id, created_at)
      VALUES
        ('ra-class', 'res-1', 'cg-1', null, now()),
        ('ra-activity', 'res-1', null, 'as-1', now());

      INSERT INTO staff_permission_assignments (id, staff_id, school_id, academic_year_id, permission, scopes, status, created_at, updated_at)
      VALUES
        ('spa-act-perm', 'st-1', 'sch-1', 'yr-1', 'ACTIVITY_READ', '[{"kind":"activity","activityId":"act-1"}]'::jsonb, 'active', now(), now()),
        ('spa-act-only-scope', 'st-1', 'sch-1', 'yr-1', 'TIMETABLE_READ', '[{"kind":"activity","activityId":"act-1"},{"kind":"all","grain":"activity"}]'::jsonb, 'active', now(), now()),
        ('spa-mixed-scope', 'st-1', 'sch-1', 'yr-1', 'ATTENDANCE_READ', '[{"kind":"activity","classGroupId":"cg-1"},{"kind":"all","grain":"activity"},{"kind":"class_group","classGroupId":"cg-1"}]'::jsonb, 'active', now(), now());

      INSERT INTO staff_manual_permission_assignments (id, school_id, staff_id, academic_year_id, permission, custom_scopes, use_default_scopes, status, warnings, created_at, updated_at)
      VALUES
        ('smpa-act-perm', 'sch-1', 'st-1', 'yr-1', 'ACTIVITY_CREATE', '[{"kind":"school"}]'::jsonb, false, 'active', '[]'::jsonb, now(), now()),
        ('smpa-mixed', 'sch-1', 'st-1', 'yr-1', 'ATTENDANCE_READ', '[{"kind":"activity","activityId":"act-1"},{"kind":"all","grain":"activity"},{"kind":"class_group","classGroupId":"cg-1"}]'::jsonb, false, 'active', '[{"permission":"ACTIVITY_READ","code":"no_compatible_scope"},{"permission":"ATTENDANCE_READ","code":"no_compatible_scope"}]'::jsonb, now(), now());

      INSERT INTO staff_permission_profiles (id, school_id, name, short_name, permissions, created_at, updated_at)
      VALUES
        ('prof-1', 'sch-1', 'Coordinator', 'Coord', '["STUDENT_READ","ACTIVITY_READ","ACTIVITY_CREATE","ACTIVITY_MANAGE","ACTIVITY_ENROLLMENT_MANAGE","ATTENDANCE_READ"]'::jsonb, now(), now());

      INSERT INTO staff_permission_profile_bindings (id, school_id, staff_id, profile_id, academic_year_id, custom_scopes, use_default_scopes, warnings, sort_order, created_at, updated_at)
      VALUES
        ('sppb-1', 'sch-1', 'st-1', 'prof-1', 'yr-1', '[{"kind":"activity","activityId":"act-1"},{"kind":"all","grain":"activity"},{"kind":"class_group","classGroupId":"cg-1"}]'::jsonb, false, '[{"permission":"ACTIVITY_MANAGE","code":"no_compatible_scope"},{"permission":"GRADE_READ","code":"no_compatible_scope"}]'::jsonb, 0, now(), now());

      INSERT INTO staff_permission_scope_defaults (id, school_id, staff_id, academic_year_id, scopes, created_at, updated_at)
      VALUES
        ('spsd-1', 'sch-1', 'st-1', 'yr-1', '[{"kind":"activity","classGroupId":"cg-1"},{"kind":"all","grain":"activity"},{"kind":"class_group","classGroupId":"cg-1"}]'::jsonb, now(), now());
    `)

    const eventTemplate = {
      base_message: { title: 'School', body: 'News' },
      rich_message: { subject: 'School', body: 'News' },
      simple_message: { body: 'News' },
    }
    const invitationTemplate = {
      rich_message: { subject: 'Invite', body: 'Join {{invitationLink}}' },
      simple_message: { body: 'Join {{invitationLink}}' },
    }
    const templateColumns = [
      ...EVENT_NOTIFICATION_TEMPLATE_KEYS.map(key => NOTIFICATION_TEMPLATE_SQL_COLUMNS[key]),
      'activity_reminder',
    ]
    await db.query(
      `INSERT INTO school_notification_templates (school_id, created_at, updated_at, account_invitation, ${templateColumns.join(',')})
       VALUES ('sch-1', now(), now(), $1::jsonb, ${templateColumns.map(() => '$2::jsonb').join(',')})`,
      [JSON.stringify(invitationTemplate), JSON.stringify(eventTemplate)],
    )

    await migrate(cutover)

    // Verify all 4 activity tables were dropped
    const droppedTables = await db.query<{ name: string, reg: string | null }>(`
      SELECT name, to_regclass(name)::text AS reg
      FROM (VALUES ('activities'), ('activity_enrollments'), ('class_activity_enrollments'), ('activity_sessions')) AS t(name)
      ORDER BY name
    `)
    expect(droppedTables.rows).toEqual([
      { name: 'activities', reg: null },
      { name: 'activity_enrollments', reg: null },
      { name: 'activity_sessions', reg: null },
      { name: 'class_activity_enrollments', reg: null },
    ])

    // Verify all 5 referencing columns were dropped
    const droppedColumns = await db.query<{ table_name: string, column_name: string }>(`
      SELECT table_name, column_name
      FROM information_schema.columns
      WHERE table_schema = 'public'
        AND (
          (table_name = 'schedules' AND column_name = 'activity_id')
          OR (table_name = 'attendance_records' AND column_name = 'activity_session_id')
          OR (table_name = 'staff_assignments' AND column_name = 'activity_session_id')
          OR (table_name = 'resource_assignments' AND column_name = 'activity_session_id')
          OR (table_name = 'school_notification_templates' AND column_name = 'activity_reminder')
        )
    `)
    expect(droppedColumns.rows).toEqual([])

    // Verify activity rows removed while non-activity rows remain intact
    expect((await db.query<{ id: string }>('SELECT id FROM schedules ORDER BY id')).rows).toEqual([
      { id: 'sched-lesson' },
    ])
    expect((await db.query<{ id: string }>('SELECT id FROM attendance_records ORDER BY id')).rows).toEqual([
      { id: 'att-lesson' },
    ])
    expect((await db.query<{ id: string, permissions: string[] }>('SELECT id, permissions FROM staff_assignments ORDER BY id')).rows).toEqual([
      { id: 'sa-class', permissions: ['ATTENDANCE_READ'] },
    ])
    expect((await db.query<{ id: string }>('SELECT id FROM resource_assignments ORDER BY id')).rows).toEqual([
      { id: 'ra-class' },
    ])
    expect((await db.query<{ school_id: string }>('SELECT school_id FROM school_notification_templates')).rows).toEqual([
      { school_id: 'sch-1' },
    ])

    // Verify RBAC tables cleaned while respecting nonempty scopes check
    expect((await db.query<{ id: string, permission: string, scopes: unknown[] }>(
      'SELECT id, permission, scopes FROM staff_permission_assignments ORDER BY id',
    )).rows).toEqual([
      {
        id: 'spa-mixed-scope',
        permission: 'ATTENDANCE_READ',
        scopes: [{ kind: 'class_group', classGroupId: 'cg-1' }],
      },
    ])

    expect((await db.query<{ id: string, permission: string, custom_scopes: unknown[], warnings: unknown[] }>(
      'SELECT id, permission, custom_scopes, warnings FROM staff_manual_permission_assignments ORDER BY id',
    )).rows).toEqual([
      {
        id: 'smpa-mixed',
        permission: 'ATTENDANCE_READ',
        custom_scopes: [{ kind: 'class_group', classGroupId: 'cg-1' }],
        warnings: [{ permission: 'ATTENDANCE_READ', code: 'no_compatible_scope' }],
      },
    ])

    expect((await db.query<{ id: string, custom_scopes: unknown[], warnings: unknown[] }>(
      'SELECT id, custom_scopes, warnings FROM staff_permission_profile_bindings ORDER BY id',
    )).rows).toEqual([
      {
        id: 'sppb-1',
        custom_scopes: [{ kind: 'class_group', classGroupId: 'cg-1' }],
        warnings: [{ permission: 'GRADE_READ', code: 'no_compatible_scope' }],
      },
    ])

    expect((await db.query<{ id: string, scopes: unknown[] }>(
      'SELECT id, scopes FROM staff_permission_scope_defaults ORDER BY id',
    )).rows).toEqual([
      {
        id: 'spsd-1',
        scopes: [{ kind: 'class_group', classGroupId: 'cg-1' }],
      },
    ])

    expect((await db.query<{ id: string, permissions: string[] }>(
      'SELECT id, permissions FROM staff_permission_profiles ORDER BY id',
    )).rows).toEqual([
      {
        id: 'prof-1',
        permissions: ['STUDENT_READ', 'ATTENDANCE_READ'],
      },
    ])
  }
  finally {
    await db.close()
  }
}, 60000)
