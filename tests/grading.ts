import assert from 'node:assert/strict'
import type { createSchoolClient } from '../../edaya_frontend/.generated/api-client/src/index'
import {
  scope,
  metadata,
  base,
  high,
  apply,
  retry,
  group,
  threshold,
} from './grading-data'
type Client = ReturnType<typeof createSchoolClient>
export async function verifyGrading(
  staff: Client,
  teacher: Client,
  studentId: string,
  expected: any,
) {
  const { commands: c, queries: q, entities: e } = staff
  function same(actual: unknown, reference: unknown) {
    const normalize = (value: unknown) =>
      JSON.parse(
        JSON.stringify(value, (k, s) => {
          if (k === 'workId') {
            assert.match(s, /^[a-f0-9-]{36}$/)
            return 'generated'
          }
          if (k === 'createdAt') {
            assert.ok(Number.isFinite(Date.parse(s)))
            return 'date'
          }
          return k === 'studentId' && s === studentId ? 's1' : s
        }),
      )
    assert.deepEqual(normalize(actual), normalize(reference))
  }
  same(await q.getReportConfiguration(scope), expected.initial)
  await assert.rejects(teacher.commands.configureGradeScale(metadata), {
    status: 403,
  })
  same(await c.configureGradeScale(metadata), expected.empty)
  same(await c.configureGradeScale(base), expected.low)
  same(await c.configureGradeScale(high), expected.full)
  same(await c.configureGradeScale(base), expected.full)
  await assert.rejects(
    c.configureGradeScale({ ...high, requestId: 'outdated' }),
    { code: 'GRADE_SCALE_REVISION_CONFLICT' },
  )
  await assert.rejects(
    c.configureGradeScale({
      id: metadata.id,
      action: 'remove-interval',
      intervalId: 'remedial',
      expectedRevision: 2,
      requestId: 'base',
    }),
    { code: 'BASE_INTERVAL_REQUIRED' },
  )
  same(await e.gradeScales.list({ schoolId: 'eden' }), [expected.full])
  same(await e.gradeScales.get(metadata.id), expected.full)
  same(await e.gradeScales.one({ id: metadata.id }), expected.full)
  assert.equal((await e.gradeScales.count({ id: metadata.id })).count, 1)
  await assert.rejects(c.configureGrading({ ...apply, confirmed: false }), {
    code: 'GRADING_CONFIRMATION_REQUIRED',
  })
  await assert.rejects(
    c.configureGrading({ ...apply, expectedScaleRevision: 1 }),
    { code: 'GRADING_REVISION_CONFLICT' },
  )
  await assert.rejects(teacher.commands.configureGrading(apply), {
    status: 403,
  })
  const queued = await c.configureGrading(apply)
  same(queued, expected.queued)
  const restarted = await c.retryGrading(retry)
  same(restarted, expected.restarted)
  assert.notEqual(
    restarted.gradingPolicies[0].workId,
    queued.gradingPolicies[0].workId,
  )
  await assert.rejects(
    c.configureGradeScale({
      id: metadata.id,
      action: 'delete',
      expectedRevision: 2,
      requestId: 'delete',
    }),
    { code: 'GRADE_SCALE_IN_USE' },
  )
  await assert.rejects(
    c.configureReportModules({
      ...group,
      requestId: 'foreign',
      assignments: [{ subjectId: 'other', moduleId: 'languages' }],
    }),
    { status: 403 },
  )
  same(await q.getReportConfiguration(scope), expected.initial)
  same(await c.configureReportModules(group), expected.configured)
  await assert.rejects(
    c.configureReportSettings({ ...threshold, passThreshold: 40.05 }),
    { code: 'INVALID_REPORT_PASS_THRESHOLD' },
  )
  same(await c.configureReportSettings(threshold), expected.passing)
  same(await c.configureReportModules(group), expected.passing)
  await assert.rejects(
    c.configureReportModules({ ...group, requestId: 'stale' }),
    { code: 'REPORT_CONFIGURATION_REVISION_CONFLICT' },
  )
  let level = queued
  for (
    let i = 0;
    i < 48 && level.gradingPolicies[0].status === 'updating';
    i++
  ) {
    await Bun.sleep(250)
    level = await e.gradeLevels.get(scope.gradeLevelId)
  }
  same(level, expected.current)
  same(await c.configureGrading(apply), expected.current)
  same(await e.assessmentResults.get('score'), expected.score)
  await assert.rejects(c.retryGrading({ ...retry, requestId: 'too-late' }), {
    code: 'GRADING_RETRY_CONFLICT',
  })
  console.log(
    'PASS scale thresholds, grading job restart, original grade preservation, report modules, pass threshold, rollback and stale revisions against TypeScript',
  )
}
