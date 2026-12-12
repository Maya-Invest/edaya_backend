import { reportsReference } from './reports-reference'
import type { createCurriculumTestApp } from '../../edaya_backend/package/domain-service/tests/support/create-test-app'
import {
  propose,
  revision,
  register,
  attendanceChange,
} from './correction-data'
type Fixture = Awaited<ReturnType<typeof createCurriculumTestApp>>
export async function correctionsReference(
  f: Fixture,
  teacher: Fixture['app'],
) {
  const { app } = f
  const own = teacher.teacherCorrectionsWorkflow,
    review = app.teacherCorrectionsWorkflow
  const submitted = await own.request(structuredClone(propose))
  const correctionId = submitted.id
  const revised = await own.revise(revision(correctionId))
  const detail = await app.getTeacherCorrection({ correctionId })
  const author = await teacher.getTeacherCorrection({ correctionId })
  const queue = await app.listTeacherCorrections({ workflow: 'logbook' })
  const approved = await review.decide('approve', {
    requestId: 'approve',
    expectedVersion: 1,
    correctionId,
  })
  const result = await teacher.getTeacherWorkflowState({
    proposal: propose.proposal,
  })
  const occurrence = { ...register, date: new Date(register.date) }
  await teacher.attendanceWorkflow.submit({
    occurrence,
    requestId: 'submit',
    expectedVersion: 0,
    entries: [
      {
        studentId: 's1',
        status: 'absent',
        notes: 'Late bus',
        teacherExplanation: 'Teacher only',
      },
    ],
  })
  if (process.env.EDAYA_SECOND_ATTENDANCE === '1') {
    await teacher.attendanceWorkflow.submit({
      occurrence: { ...occurrence, date: new Date('2026-09-08') },
      requestId: 'second-school-day',
      expectedVersion: 0,
      entries: [{ studentId: 's1', status: 'present' }],
    })
  }
  const reports = await reportsReference(f, teacher)
  const mark = (await teacher.getAttendanceCall({ occurrence })).records[0]!
  const input = attendanceChange(mark.id)
  const ask = await own.request(input)
  const official = await teacher.getTeacherWorkflowState({
    proposal: input.proposal,
  })
  const pending = await teacher.getAttendanceCall({ occurrence })
  const accepted = await review.decide('approve', {
    requestId: 'accept',
    expectedVersion: 0,
    correctionId: ask.id,
  })
  const applied = await teacher.getTeacherWorkflowState({
    proposal: input.proposal,
  })
  const call = await teacher.getAttendanceCall({ occurrence })
  return {
    reports,
    submitted,
    revised,
    detail,
    author,
    queue,
    approved,
    result,
    mark,
    ask,
    official,
    pending,
    accepted,
    applied,
    call,
  }
}
