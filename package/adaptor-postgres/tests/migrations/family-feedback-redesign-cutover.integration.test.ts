import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { PGlite } from '@electric-sql/pglite'
import { expect, test } from 'bun:test'
import { migrationDirectory } from '../support/authorization-database'

test('0071 cutover recreates all eight family feedback tables, indexes, and scheduler triggers', async () => {
  const db = new PGlite()
  const cutover = '0071_simplify_family_feedback.sql'
  const migrate = (name: string) => db.exec(readFileSync(join(migrationDirectory, name), 'utf8'))

  try {
    for (const file of readdirSync(migrationDirectory).filter(name => name.endsWith('.sql') && name < cutover).sort()) {
      await migrate(file)
    }

    await db.exec(`
      INSERT INTO schools (id, name, short_name, time_zone, created_at)
      VALUES ('sch-1', 'School', 'SCH', 'UTC', now());

      INSERT INTO family_feedback_campaigns (
        id, school_id, academic_year_id, academic_period_id,
        class_group_id, class_subject_id, teacher_assignment_id, teacher_id, subject_id,
        question_version, status, created_at, updated_at
      )
      VALUES (
        'legacy-camp', 'sch-1', 'ay-1', 'per-1',
        'cg-1', 'cs-1', 'ta-1', 't-1', 'sub-1',
        'family-feedback.v1', 'draft', now(), now()
      );
    `)

    await migrate(cutover)

    const tables = await db.query<{ tablename: string }>(`
      SELECT tablename
      FROM pg_tables
      WHERE schemaname = 'public' AND tablename LIKE 'family_feedback_%'
      ORDER BY tablename
    `)
    expect(tables.rows.map(r => r.tablename)).toEqual([
      'family_feedback_campaign_classes',
      'family_feedback_campaigns',
      'family_feedback_comment_read_audit',
      'family_feedback_responses',
      'family_feedback_slots',
      'family_feedback_snapshots',
      'family_feedback_targets',
      'family_feedback_templates',
    ])

    const campaignCols = await db.query<{ column_name: string }>(`
      SELECT column_name
      FROM information_schema.columns
      WHERE table_schema = 'public' AND table_name = 'family_feedback_campaigns'
      ORDER BY column_name
    `)
    const colNames = campaignCols.rows.map(r => r.column_name)
    expect(colNames).toContain('title')
    expect(colNames).toContain('template_id')
    expect(colNames).toContain('template_snapshot')
    expect(colNames).not.toContain('moderator_staff_id')
    expect(colNames).not.toContain('theme_draft')
    expect(colNames).not.toContain('teacher_assignment_id')
    expect(colNames).not.toContain('question_version')

    const indexes = await db.query<{ indexname: string }>(`
      SELECT indexname
      FROM pg_indexes
      WHERE schemaname = 'public' AND tablename LIKE 'family_feedback_%'
      ORDER BY indexname
    `)
    const indexNames = new Set(indexes.rows.map(r => r.indexname))
    for (const expectedIndex of [
      'family_feedback_templates_default_uidx',
      'family_feedback_campaign_classes_uidx',
      'family_feedback_targets_assignment_uidx',
      'family_feedback_slots_identity_uidx',
      'family_feedback_responses_slot_uidx',
      'family_feedback_snapshots_target_uidx',
      'family_feedback_comment_read_audit_target_idx',
    ]) {
      expect(indexNames.has(expectedIndex)).toBe(true)
    }

    const triggers = await db.query<{ event_object_table: string, trigger_name: string }>(`
      SELECT DISTINCT event_object_table, trigger_name
      FROM information_schema.triggers
      WHERE event_object_schema = 'public'
        AND event_object_table IN ('family_feedback_campaigns', 'family_feedback_slots')
      ORDER BY event_object_table, trigger_name
    `)
    expect(triggers.rows).toEqual([
      { event_object_table: 'family_feedback_campaigns', trigger_name: 'scheduler_DELETE_advanceFamilyFeedbackCampaigns' },
      { event_object_table: 'family_feedback_campaigns', trigger_name: 'scheduler_INSERT_advanceFamilyFeedbackCampaigns' },
      { event_object_table: 'family_feedback_campaigns', trigger_name: 'scheduler_UPDATE_advanceFamilyFeedbackCampaigns' },
      { event_object_table: 'family_feedback_slots', trigger_name: 'scheduler_DELETE_advanceFamilyFeedbackCampaigns' },
      { event_object_table: 'family_feedback_slots', trigger_name: 'scheduler_INSERT_advanceFamilyFeedbackCampaigns' },
      { event_object_table: 'family_feedback_slots', trigger_name: 'scheduler_UPDATE_advanceFamilyFeedbackCampaigns' },
    ])

    await db.exec(`DELETE FROM scheduler_signals WHERE kind = 'advanceFamilyFeedbackCampaigns' AND source_id = 'sch-1';`)

    await db.exec(`
      INSERT INTO family_feedback_templates (id, school_id, title, questions, allow_comment, is_default, created_at, updated_at)
      VALUES ('tpl-1', 'sch-1', 'Default', '[{"id":"q1","label":"Communication","order":1}]'::jsonb, false, true, now(), now());

      INSERT INTO family_feedback_campaigns (id, school_id, title, academic_year_id, template_id, status, created_at, updated_at)
      VALUES ('camp-1', 'sch-1', 'Term 1', 'ay-1', 'tpl-1', 'draft', now(), now());
    `)

    const signals = await db.query<{ kind: string, source_id: string, revision: string }>(`
      SELECT kind, source_id, revision::text
      FROM scheduler_signals
      WHERE kind = 'advanceFamilyFeedbackCampaigns' AND source_id = 'sch-1'
    `)
    expect(signals.rows).toHaveLength(1)
    expect(Number(signals.rows[0]!.revision)).toBeGreaterThanOrEqual(1)
  }
  finally {
    await db.close()
  }
})
