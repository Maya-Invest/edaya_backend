import assert from 'node:assert/strict'
import type { createSchoolClient } from '../../edaya_frontend/.generated/api-client/src/index'
import { assessmentData } from './assessment-data'
type Client = ReturnType<typeof createSchoolClient>
export async function verifyAssessments(
  staff: Client,
  teacher: Client,
  guardian: Client,
  studentId: string,
  expected: any,
  runtime: { dart: string; cfg: string; token: string; origin: string },
) {
  const data = assessmentData(studentId)
  const {
    create,
    update,
    complete,
    key,
    mark,
    batch,
    submit,
    change,
    revision,
    decision,
    period,
    list,
  } = data
  const { commands, queries } = teacher
  const q = staff.queries
  const ids = new Map<string, string>()
  const pair = (left: string, right: string, name: string) => {
    assert.ok(left && right)
    ids.set(left, name)
    ids.set(right, name)
  }
  function same(actual: unknown, baseline: unknown) {
    const normalize = (v: unknown) =>
      JSON.parse(
        JSON.stringify(v, (k, s) => {
          if (['at', 'createdAt', 'submittedAt', 'decidedAt'].includes(k))
            return 'time'
          if (s === studentId || s === 's1') return 'student'
          if (k === 'firstName' && ['Ann', 'Ben'].includes(s)) return 'pupil'
          return ids.get(s) ?? s
        }),
      )
    assert.deepEqual(normalize(actual), normalize(baseline))
  }
  await assert.rejects(
    commands.createAssessment({ ...create, classGroupId: 'b' }),
    { status: 403 },
  )
  same(await commands.createAssessment(create), expected.created)
  same(await commands.updateAssessment(update), expected.updated)
  same(await commands.completeAssessment(complete), expected.completed)
  same(
    await q.getAssessmentEditorContext({ classGroupId: 'a', periodId: 'p1' }),
    expected.editor,
  )
  same(await queries.getAssessmentMarksReview(key), expected.empty)
  await assert.rejects(
    commands.recordAssessmentResult({ ...mark, expectedRevision: 1 }),
    { code: 'MARKS_REVISION_CONFLICT' },
  )
  await assert.rejects(
    commands.recordAssessmentResult({ ...mark, expectedGradingRevision: 1 }),
    { code: 'GRADING_REVISION_CONFLICT' },
  )
  await assert.rejects(
    commands.recordAssessmentResult({ ...mark, score: 25 }),
    { code: 'SCORE_EXCEEDS_MAX_SCORE' },
  )
  await assert.rejects(
    commands.submitAssessmentMarks({ ...submit, expectedRevision: 2 }),
    { code: 'MARKS_INCOMPLETE' },
  )
  same(await commands.recordAssessmentResult(mark), expected.scored)
  const lookup = { ...key, studentId }
  assert.deepEqual(await guardian.queries.getGuardianAssessmentResult(lookup), {
    mark: null,
  })
  assert.deepEqual(await guardian.entities.assessmentResults.list(lookup), [])
  await assert.rejects(guardian.queries.getAssessmentMarksReview(key), {
    status: 403,
  })
  await assert.rejects(staff.commands.removeAssessment(key), {
    code: 'ASSESSMENT_HAS_MARKS',
  })
  const dart = Bun.spawn(
    [
      runtime.dart,
      '--packages=' + runtime.cfg,
      'tests/marks.dart',
      runtime.origin,
    ],
    {
      env: {
        ...process.env,
        EDAYA_TEST_TOKEN: runtime.token,
        EDAYA_ASSESSMENT: JSON.stringify(data),
      },
      stdout: 'pipe',
      stderr: 'inherit',
    },
  )
  const saved = await new Response(dart.stdout).text()
  assert.equal(await dart.exited, 0)
  same(JSON.parse(saved), expected.recorded)
  same(await commands.recordAssessmentResults(batch), expected.recorded)
  const draft = await queries.getAssessmentMarksReview(key)
  pair(
    draft.assessment.marksReview.editedBySubjectIds[0],
    expected.submitted.marksReview.submittedBy,
    'teacher',
  )
  same(draft, expected.draft)
  same(await commands.submitAssessmentMarks(submit), expected.submitted)
  same(await commands.submitAssessmentMarks(submit), expected.submitted)
  assert.equal(
    (await guardian.queries.getGuardianAssessmentResult(lookup)).mark?.score,
    15,
  )
  await assert.rejects(
    commands.recordAssessmentResult({
      ...mark,
      requestId: 'overwritten',
      expectedRevision: 5,
    }),
    { code: 'ASSESSMENT_MARKS_FROZEN' },
  )
  await assert.rejects(staff.commands.updateAssessment(update), {
    code: 'ASSESSMENT_MARKS_FROZEN',
  })
  const request = await commands.requestAssessmentMarksCorrection(change)
  pair(request.id, expected.request.id, 'review')
  same(request, expected.request)
  await assert.rejects(
    commands.requestAssessmentMarksCorrection({
      ...change,
      requestId: 'twice',
    }),
    { code: 'MARKS_CORRECTION_PENDING' },
  )
  const revised = await commands.reviseAssessmentMarksCorrection(
    revision(request.id),
  )
  same(revised, expected.revised)
  const decide = decision(request.id)
  await assert.rejects(commands.approveAssessmentMarksCorrection(decide), {
    status: 403,
  })
  same(await q.listAssessmentMarksReviews({}), expected.queue)
  same(await q.getAssessmentMarksReview(key), expected.review)
  const approved = await staff.commands.approveAssessmentMarksCorrection(decide)
  pair(approved.decidedBy, expected.accepted.decidedBy, 'staff')
  same(approved, expected.accepted)
  same(await queries.getAssessmentMarksReview(key), expected.after)
  same(await commands.recordAssessmentResult(mark), expected.replay)
  same(await queries.getTeacherEvaluationList(list), expected.evaluations)
  same(await queries.getTeacherSubjectPeriodSummary(period), expected.summary)
  same(await commands.listClassSubjectAssessmentResultsForPeriod(period), [
    expected.replay,
  ])
  const { assessments, assessmentResults } = guardian.entities
  for (const [entity, id, reference] of [
    [assessments, create.id, expected.after.assessment],
    [assessmentResults, mark.id, expected.replay],
  ] as const) {
    same(await entity.get(id), reference)
    same(await entity.one({ id }), reference)
    assert.equal((await entity.count({ id })).count, 1)
    same(await entity.list({ id }), [reference])
  }
  const { family } = expected
  const child = { studentId, periodId: 'p1' }
  const subject = { ...child, subjectId: 'literature', limit: 1 }
  const familyQueries = guardian.queries
  same(await familyQueries.getGuardianPeriodOverview(child), family.overview)
  same(await familyQueries.getGuardianPeriodResults(child), family.results)
  same(await familyQueries.getGuardianSubjectMarks(subject), family.subject)
  await assert.rejects(
    familyQueries.getGuardianSubjectMarks({ ...subject, cursor: 'invalid' }),
    { status: 400 },
  )
  await assert.rejects(
    familyQueries.getGuardianPeriodOverview({ ...child, studentId: 's3' }),
    { status: 403 },
  )
  const missing = await familyQueries.getGuardianSubjectMarks({
    ...subject,
    subjectId: 'other',
  })
  assert.equal(missing.section, null)
  assert.deepEqual(missing.marks, [])
  const occurrence = await familyQueries.getGuardianOccurrenceDetail({
    studentId,
    academicYearId: 'y1',
    occurrenceId: 'workshop',
    kind: 'lesson',
  })
  for (const result of [occurrence, family.occurrence]) {
    result.occurrence.logbook.chapters.sort((a: any, b: any) =>
      a.name.localeCompare(b.name),
    )
  }
  same(occurrence, family.occurrence)
  same(await q.getStudentGradeHistory({ studentId }), family.history)
  await assert.rejects(familyQueries.getStudentGradeHistory({ studentId }), {
    status: 403,
  })
  const next = { ...change, expectedRevision: 6, requestId: 'second' }
  const second = await commands.requestAssessmentMarksCorrection(next)
  const rejected = await staff.commands.rejectAssessmentMarksCorrection({
    requestId: 'decline',
    correctionId: second.id,
    expectedVersion: 0,
    reason: 'No change',
  })
  assert.equal(rejected.status, expected.rejected.status)
  const third = await commands.requestAssessmentMarksCorrection({
    ...next,
    requestId: 'third',
  })
  assert.equal(
    (
      await commands.withdrawAssessmentMarksCorrection({
        requestId: 'withdraw',
        correctionId: third.id,
        expectedVersion: 0,
      })
    ).status,
    expected.withdrawn.status,
  )
  const other = await staff.commands.createAssessment({
    ...create,
    id: 'unused',
  })
  await assert.rejects(commands.removeAssessment({ assessmentId: other.id }), {
    status: 403,
  })
  await staff.commands.removeAssessment({ assessmentId: other.id })
  const task = await staff.commands.createAssessment({ ...create, id: 'task' })
  const compliance = await commands.recordAssessmentResultCompliance({
    id: 'task-status',
    studentId,
    assessmentId: task.id,
    requestId: 'met',
    expectedRevision: 0,
    status: 'met',
  })
  assert.equal(compliance.status, 'met')
  assert.equal(compliance.score, undefined)
  await commands.recordAssessmentResult({
    id: 'task-status',
    studentId,
    assessmentId: task.id,
    requestId: 'graded',
    expectedRevision: 1,
    designation: 'exempt',
  })
  const grades = await q.getStudentGradeHistory({ studentId, limit: 1 })
  assert.equal(grades.total, 2)
  assert.equal(grades.graded, 1)
  assert.equal(grades.items[0].id, 'task-status')
  assert.ok(grades.nextCursor)
  const rest = await q.getStudentGradeHistory({
    studentId,
    cursor: grades.nextCursor,
  })
  assert.deepEqual(rest.items, family.history.items)
  assert.equal(rest.nextCursor, null)
  await assert.rejects(
    q.getStudentGradeHistory({
      studentId,
      cursor: grades.nextCursor,
      subject: 'Literature',
    }),
    { status: 400 },
  )
  console.log(
    'PASS assessment drafts, lost mobile batch, submission, guardian visibility, corrected marks, rankings and teacher summaries compared with TypeScript',
  )
}
