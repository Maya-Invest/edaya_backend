import type { createCurriculumTestApp } from '../../edaya_backend/package/domain-service/tests/support/create-test-app'
import { incidentData } from './incident-data'
type Fixture = Awaited<ReturnType<typeof createCurriculumTestApp>>
export async function incidentsReference(f: Fixture, teacher: Fixture['app']) {
  const { app } = f
  const {
    incident,
    incidentId,
    link,
    edit,
    follow,
    takeover,
    action,
    outcome,
  } = incidentData('s1')
  const own = teacher.teacherCorrectionsWorkflow
  const behavior = app.behaviorWorkflow
  const record = (
    await teacher.behaviorWorkflow.recordIncident({
      ...incident,
      date: new Date(incident.date),
    } as any)
  ).data
  const participant = (
    await teacher.behaviorWorkflow.addStudentInvolvement(link as any)
  ).data
  const selection = { classGroupId: 'a' }
  const page = await teacher.getTeacherIncidents(selection)
  const edited = await own.editIncident(edit)
  const followed = await own.appendFollowUp(follow)
  const taken = await app.teacherCorrectionsWorkflow.takeOverIncident(takeover)
  const detail = await teacher.getTeacherIncidentDetail({
    ...selection,
    incidentId,
  })
  const options = await app.getIncidentLessonOptions({
    ...selection,
    q: 'read',
    selectedId: 'lesson-1',
  })
  const configured = (await behavior.configureDisciplinaryAction(action as any))
    .data
  const resolved = await behavior.resolveIncidentWithOutcomes(outcome as any)
  const sanctions = await app.getIncidentSanctions({ incidentId })
  const request = {
    requestId: 'incident-correction',
    expectedVersion: (
      await teacher.getTeacherIncidentDetail({ ...selection, incidentId })
    ).eligibility.version,
    reason: 'Check',
    proposal: { ...edit.proposal, title: 'Reading together' },
  }
  const correction = await own.request(request)
  const queue = await app.listTeacherCorrections({ workflow: 'discipline' })
  const review = await app.getTeacherCorrection({ correctionId: correction.id })
  const accepted = await app.teacherCorrectionsWorkflow.decide('approve', {
    requestId: 'confirm-case',
    correctionId: correction.id,
    expectedVersion: 0,
  })
  const after = await teacher.getTeacherIncidentDetail({
    ...selection,
    incidentId,
  })
  return {
    record,
    participant,
    page,
    edited,
    followed,
    taken,
    detail,
    options,
    configured,
    resolved: {
      incident: resolved.incident.data,
      involvements: resolved.involvements.map((r) => r.data),
      sanctions: resolved.sanctions.map((r) => r.data),
    },
    sanctions,
    correction,
    queue,
    review,
    accepted,
    after,
  }
}
