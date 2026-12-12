import { releaseCorrection, waitDocument, verifyBulletins } from './documents'
import assert from 'node:assert/strict'
import {
  target,
  aggregate,
  generatedAt,
  publishedAt,
  update,
  recalculate,
} from './report-data'
import type { createSchoolClient } from '../../edaya_frontend/.generated/api-client/src/index'
type Client = ReturnType<typeof createSchoolClient>
export async function verifyReports(
  staff: Client,
  teacher: Client,
  guardian: Client,
  studentId: string,
  expected: any,
  docs: any,
  runtime: { dart: string; cfg: string; origin: string; token: string },
) {
  const child = { studentId, periodId: 'p1' }
  const group = { classGroupId: 'a', periodId: 'p1' }
  const key = { id: 'bulletin', ...child }
  const { commands: c, queries: q, entities: e } = staff
  const same = (actual: any, reference: any) => {
    function normalize(v: any) {
      return JSON.parse(
        JSON.stringify(v, (k, s) => {
          if (
            k === 'sourceVersion' &&
            studentId === 's2' &&
            s ===
              expected.annual.aggregation.sourceReportVersions[0]
                .sourceVersion &&
            v === reference
          )
            return expected.alternateVersion
          if (k === 'attendanceSummary') {
            const total = s.presentCount + s.absenceCount + s.lateCount
            return {
              total,
              attendanceRate: total ? s.presentCount / total : 0,
              ...s,
            }
          }
          if (['generatedAt', 'publishedAt'].includes(k) && s) {
            assert.ok(Number.isFinite(Date.parse(s)))
            return 'time'
          }
          if (k === 'studentName' && s === 'Ann Test') return 'Ben Test'
          return k === 'studentId' && s === studentId ? 's1' : s
        }),
      )
    }
    assert.deepEqual(normalize(actual), normalize(reference))
  }
  same(await teacher.queries.getClassReportRoster(group), expected.before)
  same(await guardian.queries.getGuardianPeriodResults(child), expected.preview)
  await assert.rejects(guardian.queries.getClassReportRoster(group), {
    status: 403,
  })
  await assert.rejects(teacher.commands.generateReportCardResult(key), {
    status: 403,
  })
  const incomplete = await c.generateReportCardResult({ ...key, generatedAt })
  same(incomplete, expected.incomplete)
  const publish = { ...expected.publish, studentId, publishedAt }
  await assert.rejects(
    c.publishReportCardResult({
      ...publish,
      reviewedDraftVersion: incomplete.version,
    }),
    { code: 'REPORT_CARD_MARKS_NOT_SUBMITTED' },
  )
  await teacher.commands.submitAssessmentMarks({
    requestId: 'submit-task',
    assessmentId: 'task',
    expectedRevision: 2,
  })
  const draft = await c.generateReportCardResult(key)
  same(draft, expected.draft)
  same(await teacher.queries.getClassReportRoster(group), expected.roster)
  same(await teacher.entities.results.get(key.id), expected.draft)
  assert.deepEqual(await guardian.entities.results.list(child), [])
  await assert.rejects(
    teacher.commands.writeHomeroomReportComment({
      id: key.id,
      requestId: 'old',
      expectedVersion: incomplete.version,
      teacherComment: 'Out of date',
    }),
    { code: 'REPORT_CARD_VERSION_CONFLICT' },
  )
  const note = Bun.spawn(
    [
      runtime.dart,
      '--packages=' + runtime.cfg,
      'tests/comments.dart',
      runtime.origin,
      String(draft.version),
    ],
    {
      env: { ...process.env, EDAYA_TEST_TOKEN: runtime.token },
      stderr: 'inherit',
      stdout: 'pipe',
    },
  )
  const payload = await new Response(note.stdout).text()
  assert.equal(await note.exited, 0)
  const { noted, commented } = JSON.parse(payload)
  same(noted, expected.noted)
  same(commented, expected.commented)
  same(await e.results.one(child), expected.commented)
  assert.equal((await e.results.count(child)).count, 1)
  await assert.rejects(
    c.publishReportCardResult({
      ...publish,
      reviewedDraftVersion: draft.version,
    }),
    { code: 'REPORT_REVIEW_REQUIRED' },
  )
  await assert.rejects(teacher.commands.publishReportCardResult(publish), {
    status: 403,
  })
  const [a, b] = await Promise.all([
    c.publishReportCardResult(publish),
    c.publishReportCardResult(publish),
  ])
  same(a, expected.published)
  assert.deepEqual(a, b)
  assert.equal(
    (await q.getPublishedReportCardCount({ schoolId: 'eden' })).count,
    1,
  )
  same(
    await q.getClassReportRoster({ ...group, view: 'summary' }),
    expected.summary,
  )
  same(await guardian.entities.results.get(key.id), expected.published)
  same(await guardian.queries.getGuardianPeriodResults(child), expected.result)
  await assert.rejects(
    teacher.commands.writeHomeroomReportComment({
      id: key.id,
      requestId: 'locked',
      expectedVersion: a.version,
      teacherComment: 'Too late',
    }),
    { code: 'PUBLISHED_REPORT_CARD_IMMUTABLE' },
  )
  await c.createAcademicPeriod(target)
  await c.publishAcademicPeriod({ academicPeriodId: target.id })
  const yearly = { ...aggregate, studentId }
  await assert.rejects(
    c.generateReportCardResult({
      ...yearly,
      aggregation: { ...aggregate.aggregation, sourcePeriodIds: ['p1', 'p1'] },
    }),
    { code: 'AGGREGATED_REPORT_CARD_PERIODS_INVALID' },
  )
  const annual = await c.generateReportCardResult(yearly)
  same(annual, expected.annual)
  same(
    await guardian.queries.getGuardianPeriodResults({
      studentId,
      periodId: target.id,
    }),
    expected.annualPreview,
  )
  same(
    await c.publishReportCardResult({ ...expected.issue, studentId }),
    expected.issued,
  )
  const reports = () =>
    q.listDocumentIssuances({ templateKey: 'report-card.v1' })
  const first = await reports()
  assert.equal(first.length, 2)
  for (const doc of first)
    assert.equal((await waitDocument(staff, doc.id)).status, 'ready')
  await c.configureGradeScale(update)
  same(await guardian.queries.getGuardianPeriodResults(child), expected.result)
  await c.configureGrading(recalculate)
  for (let i = 0; i < 64; i++) {
    const grade = await e.gradeLevels.get('g0')
    if (grade.gradingPolicies.at(-1).status === 'completed') break
    await Bun.sleep(250)
  }
  same(await e.results.get(key.id), expected.reviewed)
  same(await guardian.queries.getGuardianPeriodResults(child), expected.after)
  same(await guardian.entities.results.get(key.id), expected.published)
  await assert.rejects(
    c.publishReportCardResult({ ...publish, id: 'wrong-review' }),
    { code: 'GRADING_REVIEW_REQUIRED' },
  )
  const revised = await c.publishReportCardResult({
    ...expected.republish,
    studentId,
  })
  same(revised, expected.updated)
  assert.equal(revised.publicationHistory[0].overallAverage, 80)
  assert.equal(revised.overallAverage, 160)
  assert.equal(
    (await guardian.queries.getGuardianPeriodOverview(child)).average,
    160,
  )
  const prior = (await reports()).find((r) => r.number?.endsWith('000003'))!
  assert.equal((await waitDocument(staff, prior.id)).status, 'ready')
  const previous = await guardian.queries.grantDocumentDownload({
    id: prior.id,
  })
  const reference = expected.comments
  const { input } = reference
  const eligibility = await teacher.queries.getTeacherWorkflowState({
    proposal: input.proposal,
  })
  const request = await teacher.commands.requestTeacherCorrection(input)
  const correctionId = request.id
  const labels = new Map<string, string>()
  for (const v of [request, reference.request]) {
    labels.set(v.authorSubjectId, 'teacher')
    labels.set(v.id, 'correction')
  }
  function equivalent(actual: any, expected: any) {
    const scrub = (item: any) =>
      JSON.parse(
        JSON.stringify(item, (key, value) => {
          if (['createdAt', 'decidedAt', 'at'].includes(key)) return 'time'
          if (value === studentId) return 's1'
          if (value === 'Ann Test') return 'Ben Test'
          if (key === 'documentIssuanceId' || key === 'issuanceId') {
            assert.ok(value)
            return 'issuance'
          }
          return labels.get(value) ?? value
        }),
      )
    same(scrub(actual), scrub(expected))
  }
  equivalent(eligibility, reference.eligibility)
  equivalent(request, reference.request)
  const decision = {
    requestId: 'verify-comment',
    expectedVersion: 0,
    correctionId,
    confirmConsequences: true,
  }
  await assert.rejects(
    c.approveTeacherCorrection({ ...decision, confirmConsequences: false }),
    { code: 'CORRECTION_CONFIRM_CONSEQUENCES' },
  )
  const accepted = await c.approveTeacherCorrection(decision)
  labels.set(accepted.decidedBy, 'staff')
  labels.set(reference.accepted.decidedBy, 'staff')
  equivalent(accepted, reference.accepted)
  equivalent(
    await q.getTeacherCorrection({ correctionId }),
    reference.reviewedComment,
  )
  equivalent(
    await q.listTeacherCorrections({
      workflow: 'report_comments',
      periodId: 'p1',
      status: 'approved_pending_publication',
    }),
    reference.options,
  )
  equivalent(
    await teacher.queries.getTeacherCorrection({ correctionId }),
    reference.author,
  )
  const changed = await teacher.commands.reviseTeacherCorrection({
    ...input,
    expectedVersion: 1,
    requestId: 'clarify',
    correctionId,
    reason: 'Clarification',
  })
  equivalent(changed, reference.changed)
  equivalent(
    await teacher.queries.getTeacherWorkflowState({ proposal: input.proposal }),
    reference.pending,
  )
  await c.approveTeacherCorrection({
    ...decision,
    expectedVersion: 2,
    requestId: 'verify-again',
  })
  const replacement = {
    ...decision,
    expectedVersion: 3,
    requestId: 'publish-comment',
  }
  await assert.rejects(
    teacher.commands.publishReportCommentCorrection(replacement),
    { status: 403 },
  )
  const issued = await c.publishReportCommentCorrection(replacement)
  equivalent(issued, reference.final)
  assert.deepEqual(await c.publishReportCommentCorrection(replacement), issued)
  same(
    await guardian.queries.getGuardianPeriodResults(child),
    reference.visible,
  )
  await assert.rejects(teacher.queries.getTeacherCorrection({ correctionId }), {
    status: 403,
  })
  await assert.rejects(
    teacher.commands.requestTeacherCorrection({
      ...input,
      requestId: 'before-ready',
    }),
    { code: 'REPORT_REVISION_PENDING' },
  )
  // Compare at the same point in both workers while the renderer holds the replacement.
  const issuance = { id: issued.documentIssuanceId! }
  for (let n = 0; n < 120; n++) {
    if ((await q.getDocumentIssuance(issuance)).status !== 'requested') break
    await Bun.sleep(100)
  }
  assert.equal(reference.during.original.documentOutcome.status, 'rendering')
  equivalent(await q.getTeacherCorrection({ correctionId }), reference.during)
  assert.equal((await fetch(previous.downloadUrl)).status, 200)
  console.log(
    'PASS report drafts, ranking revisions, mobile teacher comment retry, publication review, immutable comments and family results against TypeScript',
  )
  return async () => {
    releaseCorrection()
    const id = issued.documentIssuanceId!
    const ready = await waitDocument(staff, id)
    assert.equal(ready.status, 'ready', ready.failureCode)
    assert.equal(ready.replacesIssuanceId, prior.id)
    assert.equal((await fetch(previous.downloadUrl)).status, 403)
    equivalent(await q.getTeacherCorrection({ correctionId }), reference.done)
    equivalent(
      await teacher.queries.getTeacherWorkflowState({
        proposal: input.proposal,
      }),
      reference.state,
    )
    same(await guardian.queries.getGuardianPeriodResults(child), docs.revised)
    const visible = await guardian.entities.results.get(key.id)
    assert.equal(visible.teacherComment, 'Shows initiative')
    assert.equal(visible.overallAverage, 160)
    assert.equal(
      (await e.results.get(key.id)).publicationHistory[0].teacherComment,
      'Excellent progress',
    )
    return verifyBulletins(staff, teacher, guardian, studentId, docs, id)
  }
}
