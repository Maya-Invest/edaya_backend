import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { PGlite } from '@electric-sql/pglite'
import { expect, test } from 'bun:test'
import { migrationDirectory } from '../support/authorization-database'

test('numeric-only grading cutover drops mention columns and strips non-numeric grading metadata', async () => {
  const db = new PGlite()
  const cutover = '0070_numeric_only_grading.sql'
  const migrate = (name: string) => db.exec(readFileSync(join(migrationDirectory, name), 'utf8'))

  try {
    for (const file of readdirSync(migrationDirectory).filter(name => name.endsWith('.sql') && name < cutover).sort()) {
      await migrate(file)
    }

    const rangesWithGpa = [
      { id: 'low', letter: 'I', interpretation: 'Insuffisant', minScore: 0, maxScore: 10, gpaValue: 1 },
      { id: 'high', letter: 'TB', interpretation: 'Très-Bien', minScore: 10, maxScore: 20, gpaValue: 4 },
    ]
    const policySnapshot = [
      {
        academicYearId: 'yr-1',
        revision: 1,
        mode: 'numeric-first',
        aggregateLabel: 'Moyenne générale',
        numericEquivalents: { '1:low': 8 },
        status: 'completed',
        scale: {
          id: 'gs-1',
          schoolId: 'sch-1',
          name: 'Sur 20',
          shortName: '/20',
          minScore: 0,
          maxScore: 20,
          decimalPlaces: 2,
          roundingMode: 'nearest',
          intervalConvention: 'continuous',
          revision: 1,
          isDefault: true,
          ranges: rangesWithGpa,
        },
      },
    ]
    const legacyCalc = {
      policyRevision: 1,
      scaleId: 'gs-1',
      scaleRevision: 1,
      mode: 'numeric-first',
      maximum: 20,
      decimalPlaces: 2,
      roundingMode: 'nearest',
      units: 'numeric',
      value: 16,
      reportedValue: 16,
      mention: { id: 'high', code: 'TB', label: 'Très-Bien' },
      provenance: 'numeric-normalization',
    }

    await db.exec(`
      INSERT INTO schools (id, name, short_name, time_zone, created_at)
      VALUES ('sch-1', 'School', 'SCH', 'UTC', now());

      INSERT INTO academic_years (id, school_id, name, short_name, start_date, end_date, status, created_at)
      VALUES ('yr-1', 'sch-1', '2026-2027', '26-27', '2026-09-01', '2027-06-30', 'published', now());

      INSERT INTO academic_periods (id, school_id, academic_year_id, name, short_name, start_date, end_date, is_published, created_at)
      VALUES ('per-1', 'sch-1', 'yr-1', 'Term 1', 'T1', '2026-09-01', '2026-12-20', true, now());
    `)

    await db.query(
      `INSERT INTO grade_levels (id, school_id, name, short_name, order_val, grading_policies, created_at)
       VALUES ('gl-1', 'sch-1', 'Grade 6', '6e', 1, $1::jsonb, now())`,
      [JSON.stringify(policySnapshot)],
    )

    await db.query(
      `INSERT INTO grade_scales (id, school_id, name, short_name, min_score, max_score, ranges, decimal_places, rounding_mode, interval_convention, revision, is_default, created_at)
       VALUES ('gs-1', 'sch-1', 'Sur 20', '/20', 0, 20, $1::jsonb, 2, 'nearest', 'continuous', 1, true, now())`,
      [JSON.stringify(rangesWithGpa)],
    )

    await db.exec(`
      INSERT INTO class_groups (id, school_id, grade_level_id, academic_year_id, name, short_name, created_at)
      VALUES ('cg-1', 'sch-1', 'gl-1', 'yr-1', '6e A', '6A', now());

      INSERT INTO students (id, identifier, school_id, first_name, last_name, status, created_at)
      VALUES
        ('stu-1', 'STU-1', 'sch-1', 'Kofi', 'Mensah', 'active', now()),
        ('stu-2', 'STU-2', 'sch-1', 'Awa', 'Kone', 'active', now());

      INSERT INTO assessments (id, class_group_id, class_subject_id, period_id, title, kind, max_score, coefficient, created_at)
      VALUES ('ass-1', 'cg-1', 'cs-1', 'per-1', 'Quiz 1', 'quiz', 20, 1, now());
    `)

    await db.query(
      `INSERT INTO assessment_results (id, student_id, assessment_id, score, mention_id, designation, original_entry, calculation, created_at)
       VALUES
         ('ar-num', 'stu-1', 'ass-1', 16, null, 'scored', '{"kind":"numeric","value":16,"maximum":20}'::jsonb, $1::jsonb, now()),
         ('ar-mention', 'stu-2', 'ass-1', null, 'high', 'scored', '{"kind":"mention","intervalId":"high","code":"TB","label":"Très-Bien","policyRevision":1,"points":4}'::jsonb, $1::jsonb, now())`,
      [JSON.stringify(legacyCalc)],
    )

    await db.query(
      `INSERT INTO report_card_results (
         id, student_id, class_group_id, period_id, grade_level_id, academic_year_id,
         report_configuration_revision, section_results, attendance_summary,
         assessment_result_count, overall_average, grading, aggregate_label, grading_policy_revision, status, generated_at
       )
       VALUES (
         'rc-1', 'stu-1', 'cg-1', 'per-1', 'gl-1', 'yr-1',
         0, $1::jsonb, '{}'::jsonb,
         1, 16, $2::jsonb, 'Moyenne générale', 1, 'draft', now()
       )`,
      [JSON.stringify([{ sectionId: 's1', name: 'Math', grading: legacyCalc }]), JSON.stringify(legacyCalc)],
    )

    await migrate(cutover)

    const droppedCols = await db.query<{ table_name: string, column_name: string }>(`
      SELECT table_name, column_name
      FROM information_schema.columns
      WHERE table_schema = 'public'
        AND ((table_name = 'assessment_results' AND column_name = 'mention_id')
          OR (table_name = 'report_card_results' AND column_name = 'aggregate_label'))
    `)
    expect(droppedCols.rows).toEqual([])

    const remainingMarks = await db.query<{ id: string, calculation: { mention?: unknown, [key: string]: unknown } }>(
      'SELECT id, calculation FROM assessment_results ORDER BY id',
    )
    expect(remainingMarks.rows.map(r => r.id)).toEqual(['ar-num'])
    expect(remainingMarks.rows[0]!.calculation).not.toHaveProperty('mode')
    expect(remainingMarks.rows[0]!.calculation).not.toHaveProperty('units')
    expect(remainingMarks.rows[0]!.calculation).not.toHaveProperty('provenance')
    expect(remainingMarks.rows[0]!.calculation.mention).toEqual({ id: 'high', code: 'TB', label: 'Très-Bien' })

    await expect(db.exec(`
      INSERT INTO assessment_results (id, student_id, assessment_id, score, designation, created_at)
      VALUES ('ar-bad', 'stu-2', 'ass-1', null, 'scored', now())
    `)).rejects.toThrow()

    const scaleRows = await db.query<{ ranges: Record<string, unknown>[] }>('SELECT ranges FROM grade_scales WHERE id = \'gs-1\'')
    expect(scaleRows.rows[0]!.ranges.every(range => !('gpaValue' in range))).toBe(true)

    const levelRows = await db.query<{ grading_policies: Array<{ scale: { ranges: Record<string, unknown>[] }, [key: string]: unknown }> }>('SELECT grading_policies FROM grade_levels WHERE id = \'gl-1\'')
    const policy = levelRows.rows[0]!.grading_policies[0]!
    expect(policy).not.toHaveProperty('mode')
    expect(policy).not.toHaveProperty('aggregateLabel')
    expect(policy).not.toHaveProperty('numericEquivalents')
    expect(policy.scale.ranges.every(range => !('gpaValue' in range))).toBe(true)

    const reportRows = await db.query<{ grading: Record<string, unknown>, section_results: { grading: Record<string, unknown> }[] }>(
      'SELECT grading, section_results FROM report_card_results WHERE id = \'rc-1\'',
    )
    expect(reportRows.rows[0]!.grading).not.toHaveProperty('mode')
    expect(reportRows.rows[0]!.grading).not.toHaveProperty('units')
    expect(reportRows.rows[0]!.section_results[0]!.grading).not.toHaveProperty('provenance')
  }
  finally {
    await db.close()
  }
}, 60000)
