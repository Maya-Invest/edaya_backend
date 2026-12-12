import type { createCurriculumTestApp } from '../../edaya_backend/package/domain-service/tests/support/create-test-app'
import { createGuardianActorMetadata } from '../../edaya_backend/package/domain-authorization/src/index'
import { assessmentData } from './assessment-data'
type Fixture = Awaited<ReturnType<typeof createCurriculumTestApp>>
export async function assessmentsReference(
  f: Fixture,
  teacher: Fixture['app'],
) {
  const { app } = f
  const w = teacher.assessmentsWorkflow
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
  } = assessmentData('s1')
  const created = (
    await w.createAssessment({
      ...create,
      dueAt: new Date(create.dueAt),
    } as any)
  ).data
  const updated = (await w.updateAssessment(update)).data
  const completed = (
    await w.completeAssessment({
      ...complete,
      completedAt: new Date(complete.completedAt),
    })
  ).data
  const editor = await app.getAssessmentEditorContext({
    classGroupId: 'a',
    periodId: 'p1',
  })
  const empty = await teacher.getAssessmentMarksReview(key)
  const scored = (await w.recordAssessmentResult(mark as any)).data
  const recorded = (await w.recordAssessmentResults(batch as any)).map(
    (r) => r.data,
  )
  const draft = await teacher.getAssessmentMarksReview(key)
  const submitted = (await w.submitAssessmentMarks(submit)).data
  const request = await w.requestAssessmentMarksCorrection(change as any)
  const revised = await w.reviseAssessmentMarksCorrection(
    revision(request.id) as any,
  )
  const queue = await app.listAssessmentMarksReviews({})
  const review = await app.getAssessmentMarksReview(key)
  const accepted =
    await app.assessmentsWorkflow.approveAssessmentMarksCorrection(
      decision(request.id),
    )
  const after = await teacher.getAssessmentMarksReview(key)
  const replay = (await w.recordAssessmentResult(mark as any)).data
  const evaluations = await teacher.getTeacherEvaluationList(list)
  const summary = await teacher.getTeacherSubjectPeriodSummary(period)
  const family = f.forActor(
    createGuardianActorMetadata({
      schoolId: 'eden',
      academicYearId: 'y1',
      guardianId: 'guardian-id',
      subjectId: 'family',
      requestId: 'grades',
      authenticatedAt: new Date(),
    }),
  )
  const child = { studentId: 's1', periodId: 'p1' }
  const overview = await family.getGuardianPeriodOverview(child)
  const results = await family.getGuardianPeriodResults(child)
  const subject = await family.getGuardianSubjectMarks({
    ...child,
    subjectId: 'literature',
  })
  const occurrence = await family.getGuardianOccurrenceDetail({
    studentId: 's1',
    academicYearId: 'y1',
    occurrenceId: 'workshop',
    kind: 'lesson',
  })
  const history = await app.getStudentGradeHistory({ studentId: 's1' })
  const next = { ...change, expectedRevision: 6, requestId: 'second' }
  const second = await w.requestAssessmentMarksCorrection(next as any)
  const rejected =
    await app.assessmentsWorkflow.rejectAssessmentMarksCorrection({
      requestId: 'decline',
      correctionId: second.id,
      expectedVersion: 0,
      reason: 'No change',
    })
  const third = await w.requestAssessmentMarksCorrection({
    ...next,
    requestId: 'third',
  } as any)
  const withdrawn = await w.withdrawAssessmentMarksCorrection({
    requestId: 'withdraw',
    correctionId: third.id,
    expectedVersion: 0,
  })
  return {
    rejected,
    withdrawn,
    family: { overview, results, subject, occurrence, history },
    created,
    updated,
    completed,
    editor,
    empty,
    scored,
    recorded,
    draft,
    submitted,
    request,
    revised,
    queue,
    review,
    accepted,
    after,
    replay,
    evaluations,
    summary,
  }
}
