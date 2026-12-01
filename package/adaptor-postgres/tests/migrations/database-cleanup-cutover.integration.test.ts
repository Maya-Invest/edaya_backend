import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { PGlite } from '@electric-sql/pglite'
import { expect, test } from 'bun:test'
import { migrationDirectory } from '../support/authorization-database'

test('0072 cutover drops retired archive tables and dead columns while keeping active infrastructure tables intact', async () => {
  const db = new PGlite()
  const cutover = '0072_database_cleanup.sql'
  const migrate = (name: string) => db.exec(readFileSync(join(migrationDirectory, name), 'utf8'))

  try {
    for (const file of readdirSync(migrationDirectory).filter(name => /^\d{4}_.+\.sql$/.test(name) && name < cutover).sort()) {
      await migrate(file)
    }

    await db.exec(`
      INSERT INTO consortiums (id, name, owner_subject_id, created_at)
      VALUES ('cons-1', 'Legacy Group', 'sub-owner', now());

      INSERT INTO schools (id, name, short_name, time_zone, consortium_id, created_at)
      VALUES ('sch-1', 'School One', 'SCH1', 'UTC', 'cons-1', now());

      INSERT INTO subject_categories (id, school_id, name, short_name, created_at)
      VALUES ('cat-1', 'sch-1', 'Sciences', 'SCI', now());

      INSERT INTO subjects (id, school_id, name, short_name, legacy_code, grade_level_id, academic_year_id, category_id, created_at)
      VALUES ('sub-1', 'sch-1', 'Mathematics', 'MATH', 'M01', 'gl-1', 'ay-1', 'cat-1', now());

      INSERT INTO human_identifier_counters (school_id, profile_group, counter)
      VALUES ('sch-1', 'students', 2);

      INSERT INTO human_identifier_claims (school_id, profile_group, identifier, entity_id, caller_id, attempt_id, review_token, generated, state)
      VALUES ('sch-1', 'students', 'STU-001', 'stu-1', 'caller-1', 'attempt-1', 'token-1', true, 'active');

      INSERT INTO logbook_legacy_entries (id, original, inferred_completed)
      VALUES ('entry-1', '{}'::jsonb, true);

      INSERT INTO logbook_legacy_workflows (kind, school_id, target_id, original)
      VALUES ('request', 'sch-1', 'req-1', '{}'::jsonb);

      INSERT INTO notify.devices_unscoped_legacy (subject_id, provider, token)
      VALUES ('sub-owner', 'fcm', 'legacy-unscoped-token');

      INSERT INTO notify.devices_pre_installation (tenant, subject_id, provider, token)
      VALUES ('sch-1', 'sub-owner', 'fcm', 'legacy-pre-install-token');

      INSERT INTO resources (id, school_id, name, short_name, kind, created_at)
      VALUES ('res-1', 'sch-1', 'Room 101', 'R101', 'room', now());

      INSERT INTO resource_assignments (id, resource_id, class_group_id, created_at)
      VALUES ('ra-1', 'res-1', 'cg-1', now());

      INSERT INTO service_api_keys (id, staff_member_id, school_id, key_prefix, key_hash, created_by_subject_id, created_at)
      VALUES ('key-1', 'staff-bot', 'sch-1', 'edk_', 'hash-1', 'sub-owner', now());

      INSERT INTO platform_users (id, subject_id, email, permissions, is_active, created_by_subject_id, created_at, updated_at)
      VALUES ('pu-1', 'sub-admin', 'admin@example.test', '["platform:read"]'::jsonb, true, 'sub-owner', now(), now());

      INSERT INTO s2s_clients (id, school_id, client_id, access_class, key_prefix, key_hash, created_by_subject_id, created_at)
      VALUES ('s2s-1', 'sch-1', 'client-1', 'internal', 's2s_', 'hash-2', 'sub-owner', now());
    `)

    await migrate(cutover)
    await migrate(cutover)

    const remainingDroppedPublicTables = await db.query<{ tablename: string }>(`
      SELECT tablename
      FROM pg_tables
      WHERE schemaname = 'public'
        AND tablename IN (
          'consortiums',
          'human_identifier_claims',
          'human_identifier_counters',
          'logbook_legacy_entries',
          'logbook_legacy_workflows'
        )
      ORDER BY tablename
    `)
    expect(remainingDroppedPublicTables.rows).toEqual([])

    const remainingDroppedNotifyTables = await db.query<{ tablename: string }>(`
      SELECT tablename
      FROM pg_tables
      WHERE schemaname = 'notify'
        AND tablename IN ('devices_unscoped_legacy', 'devices_pre_installation')
      ORDER BY tablename
    `)
    expect(remainingDroppedNotifyTables.rows).toEqual([])

    const droppedColumns = await db.query<{ table_name: string, column_name: string }>(`
      SELECT table_name, column_name
      FROM information_schema.columns
      WHERE table_schema = 'public'
        AND (
          (table_name = 'schools' AND column_name = 'consortium_id')
          OR (table_name = 'subjects' AND column_name = 'legacy_code')
        )
    `)
    expect(droppedColumns.rows).toEqual([])

    expect((await db.query<{ id: string }>('SELECT id FROM schools')).rows).toEqual([{ id: 'sch-1' }])
    expect((await db.query<{ id: string }>('SELECT id FROM subjects')).rows).toEqual([{ id: 'sub-1' }])
    expect((await db.query<{ id: string }>('SELECT id FROM resources')).rows).toEqual([{ id: 'res-1' }])
    expect((await db.query<{ id: string }>('SELECT id FROM resource_assignments')).rows).toEqual([{ id: 'ra-1' }])
    expect((await db.query<{ id: string }>('SELECT id FROM service_api_keys')).rows).toEqual([{ id: 'key-1' }])
    expect((await db.query<{ id: string }>('SELECT id FROM platform_users')).rows).toEqual([{ id: 'pu-1' }])
    expect((await db.query<{ id: string }>('SELECT id FROM s2s_clients')).rows).toEqual([{ id: 's2s-1' }])
  }
  finally {
    await db.close()
  }
}, 60_000)
