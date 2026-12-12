import { dispatchDocumentRender } from '../../edaya_backend/package/domain-service/src/capabilities/documents/durable-document-render'
import { ReportCardResult } from '../../edaya_backend/package/domain-core/src/domain/assessments/report-card-result'
import { reportCardAcademicVersion } from '../../edaya_backend/package/domain-core/src/domain/assessments/annual-report-card-sources'
import type { createCurriculumTestApp } from '../../edaya_backend/package/domain-service/tests/support/create-test-app'
import { createGuardianActorMetadata } from '../../edaya_backend/package/domain-authorization/src/index'
import { dispatchGradingRecalculation } from '../../edaya_backend/package/domain-service/src/capabilities/academics/durable-grading'
import {
  target,
  aggregate,
  generatedAt,
  publishedAt,
  update,
  recalculate,
} from './report-data'
import { assessmentData } from './assessment-data'
export const renderProbe: { capture?: () => Promise<void> } = {}
type Fixture = Awaited<ReturnType<typeof createCurriculumTestApp>>
export async function reportsReference(f: Fixture, teacher: Fixture['app']) {
  const school = f.app,
    api = school.assessmentsWorkflow
  const w = teacher.assessmentsWorkflow
  const child = { studentId: 's1', periodId: 'p1' }
  const group = { classGroupId: 'a', periodId: 'p1' }
  const key = { id: 'bulletin', ...child }
  const guardian = f.forActor(
    createGuardianActorMetadata({
      schoolId: 'eden',
      academicYearId: 'y1',
      guardianId: 'guardian-id',
      subjectId: 'family',
      requestId: 'report',
      authenticatedAt: new Date(),
    }),
  )
  const { create } = assessmentData('s1')
  await api.createAssessment({
    ...create,
    id: 'task',
    dueAt: new Date(create.dueAt),
  } as any)
  const special = { studentId: 's1', assessmentId: 'task', id: 'task-status' }
  await w.recordAssessmentResultCompliance({
    ...special,
    status: 'met',
    expectedRevision: 0,
    requestId: 'met',
  } as any)
  await w.recordAssessmentResult({
    ...special,
    designation: 'exempt',
    requestId: 'graded',
    expectedRevision: 1,
  } as any)
  const before = await teacher.getClassReportRoster(group)
  const preview = await guardian.getGuardianPeriodResults(child)
  const incomplete = (
    await api.generateReportCardResult({
      ...key,
      generatedAt: new Date(generatedAt),
    })
  ).data
  await w.submitAssessmentMarks({
    requestId: 'submit-task',
    assessmentId: 'task',
    expectedRevision: 2,
    expectedGradingRevision: 1,
  })
  const draft = (await api.generateReportCardResult(key)).data
  const roster = await teacher.getClassReportRoster(group)
  const noted = (
    await w.writeHomeroomReportComment({
      id: key.id,
      teacherComment: 'Excellent progress',
      expectedVersion: draft.version,
      requestId: 'homeroom',
    })
  ).data
  const commented = (
    await w.writeReportCardSectionComments({
      id: key.id,
      expectedVersion: noted.version,
      requestId: 'comments',
      sections: [
        { sectionId: 'subject:literature', comment: 'Good work' },
        { sectionId: 'module:languages', comment: 'Keep reading' },
      ],
    })
  ).data
  const publish = {
    ...key,
    reviewedGradingRevision: 1,
    reviewedReportConfigurationRevision: 2,
    reviewedDraftVersion: commented.version,
  }
  const published = (
    await api.publishReportCardResult({
      ...publish,
      publishedAt: new Date(publishedAt),
    })
  ).data
  const result = await guardian.getGuardianPeriodResults(child)
  const summary = await school.getClassReportRoster({
    ...group,
    view: 'summary',
  })
  await school.setupWorkflow.createAcademicPeriod({
    ...target,
    startDate: new Date(target.startDate),
    endDate: new Date(target.endDate),
  })
  await school.setupWorkflow.publishAcademicPeriod({
    academicPeriodId: target.id,
  })
  const yearly = { ...aggregate, studentId: child.studentId }
  const annual = (await api.generateReportCardResult(yearly)).data
  const annualPreview = await guardian.getGuardianPeriodResults({
    ...child,
    periodId: target.id,
  })
  const issue = {
    ...publish,
    id: yearly.id,
    periodId: target.id,
    reviewedDraftVersion: annual.version,
  }
  const issued = (await api.publishReportCardResult(issue)).data
  await dispatchDocumentRender(f.application)
  await api.configureGradeScale(update)
  await api.configureGrading(recalculate)
  for (let i = 0; i < 30; i++) {
    await dispatchGradingRecalculation(f.application)
    const current = (await f.schoolRepositories.gradeLevels.findById('g0'))!
    if (current.gradingPolicyFor('y1')?.status === 'completed') break
  }
  const reviewed = (await f.schoolRepositories.results.findById(key.id))!.data
  const after = await guardian.getGuardianPeriodResults(child)
  const republish = {
    ...publish,
    reviewedGradingRevision: 2,
    reviewedDraftVersion: reviewed.revisedDraft!.version,
  }
  const updated = (await api.publishReportCardResult(republish)).data
  for (let n = 0; n < 3; n++) await dispatchDocumentRender(f.application)
  const proposal = {
    workflow: 'report_comments' as const,
    targetId: 'bulletin',
    teacherComment: 'Shows initiative',
    sections: [{ sectionId: 'subject:literature', comment: 'Read widely' }],
  }
  const eligibility = await teacher.getTeacherWorkflowState({ proposal })
  const input = {
    requestId: 'opinion',
    expectedVersion: eligibility.version,
    proposal,
    reason: 'Add context',
  }
  const request = await teacher.teacherCorrectionsWorkflow.request(input)
  const correctionId = request.id
  const decision = {
    requestId: 'verify-comment',
    expectedVersion: 0,
    correctionId,
    confirmConsequences: true,
  }
  const accepted = await school.teacherCorrectionsWorkflow.decide(
    'approve',
    decision,
  )
  const reviewedComment = await school.getTeacherCorrection({ correctionId })
  const options = await school.listTeacherCorrections({
    workflow: 'report_comments',
    periodId: 'p1',
    status: 'approved_pending_publication',
  })
  const author = await teacher.getTeacherCorrection({ correctionId })
  const changed = await teacher.teacherCorrectionsWorkflow.revise({
    ...input,
    expectedVersion: 1,
    requestId: 'clarify',
    correctionId,
    reason: 'Clarification',
  })
  const pending = await teacher.getTeacherWorkflowState({ proposal })
  await school.teacherCorrectionsWorkflow.decide('approve', {
    ...decision,
    expectedVersion: 2,
    requestId: 'verify-again',
  })
  const final = await school.teacherCorrectionsWorkflow.publishReportCorrection(
    { ...decision, expectedVersion: 3, requestId: 'publish-comment' },
  )
  const visible = await guardian.getGuardianPeriodResults(child)
  const requested = await school.getTeacherCorrection({ correctionId })
  let during: typeof requested | undefined
  renderProbe.capture = async () => {
    during = await school.getTeacherCorrection({ correctionId })
  }
  try {
    await dispatchDocumentRender(f.application)
  } finally {
    delete renderProbe.capture
  }
  if (!during)
    throw new Error('Reference failed to start corrected bulletin render')
  return {
    comments: {
      done: await school.getTeacherCorrection({ correctionId }),
      state: await teacher.getTeacherWorkflowState({ proposal }),
      eligibility,
      input,
      request,
      accepted,
      reviewedComment,
      options,
      author,
      changed,
      pending,
      final,
      visible,
      during,
    },
    alternateVersion: await reportCardAcademicVersion(
      new ReportCardResult({ ...published, studentId: 's2' }),
    ),
    annual,
    annualPreview,
    issue,
    issued,
    reviewed,
    after,
    republish,
    updated,
    before,
    preview,
    incomplete,
    draft,
    roster,
    noted,
    commented,
    publish,
    published,
    result,
    summary,
  }
}
