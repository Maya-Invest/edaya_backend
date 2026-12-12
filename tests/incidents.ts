import assert from 'node:assert/strict'
import type { createSchoolClient } from '../../edaya_frontend/.generated/api-client/src/index'
import { incidentData } from './incident-data'
type Client = ReturnType<typeof createSchoolClient>
export async function verifyIncidents(
  staff: Client,
  teacher: Client,
  studentId: string,
  expected: any,
) {
  const {
    incident,
    incidentId,
    link,
    edit,
    follow,
    takeover,
    action,
    sanction,
    outcome,
  } = incidentData(studentId)
  const { commands, queries, entities } = staff
  const t = teacher.commands,
    tq = teacher.queries
  const selection = { classGroupId: 'a' }
  const selected = { incidentId, ...selection }
  const identities = new Map<string, string>()
  function pair(left: string, right: string, role: string) {
    assert.ok(left && right)
    identities.set(left, role)
    identities.set(right, role)
  }
  function same(actual: unknown, reference: unknown) {
    function normalize(value: unknown) {
      return JSON.parse(
        JSON.stringify(value, (key, item) => {
          if (
            [
              'at',
              'resolvedAt',
              'decidedAt',
              'createdAt',
              'updatedAt',
            ].includes(key)
          )
            return 'time'
          if (item === studentId || item === 's1') return 'pupil'
          if (item === 'Ann Test' || item === 'Ben Test') return 'name'
          return identities.get(item) ?? item
        }),
      )
    }
    assert.deepEqual(normalize(actual), normalize(reference))
  }
  const edited = await t.editTeacherIncident(edit)
  pair(
    edited.history[0].subjectId,
    expected.edited.history[0].subjectId,
    'author',
  )
  same(edited, expected.edited)
  same(edited.payload.before.participants[0], expected.participant)
  const { participants, actions, ...prior } = edited.payload.before
  same(prior, expected.record)
  await assert.rejects(
    t.editTeacherIncident({ ...edit, requestId: 'stale-edit' }),
    { code: 'CORRECTION_SOURCE_CHANGED' },
  )
  await assert.rejects(t.addStudentInvolvement(link), {
    code: 'STUDENT_ALREADY_LINKED_TO_INCIDENT',
  })
  await assert.rejects(t.takeOverTeacherIncident(takeover), { status: 403 })
  await assert.rejects(
    tq.getTeacherIncidentDetail({ ...selected, classGroupId: 'b' }),
    { status: 403 },
  )
  await assert.rejects(
    tq.getTeacherIncidents({ ...selection, cursor: 'bad' }),
    { status: 400 },
  )
  const page = await tq.getTeacherIncidents(selection)
  same(page, {
    ...expected.page,
    items: [{ ...expected.page.items[0], title: edit.proposal.title }],
  })
  const followed = await t.appendIncidentFollowUp(follow)
  same(followed, expected.followed)
  assert.deepEqual(await t.appendIncidentFollowUp(follow), followed)
  await assert.rejects(
    t.appendIncidentFollowUp({ ...follow, text: 'changed' }),
    { code: 'COMMAND_REPLAY_CONFLICT' },
  )
  const taken = await commands.takeOverTeacherIncident(takeover)
  pair(
    taken.history[2].subjectId,
    expected.taken.history[2].subjectId,
    'reviewer',
  )
  same(taken, expected.taken)
  assert.deepEqual(
    await commands.takeOverTeacherIncident({ ...takeover, requestId: 'again' }),
    taken,
  )
  same(await tq.getTeacherIncidentDetail(selected), expected.detail)
  assert.deepEqual(await t.editTeacherIncident(edit), edited)
  await assert.rejects(
    t.editTeacherIncident({ ...edit, requestId: 'locked', expectedVersion: 2 }),
    { code: 'CORRECTION_REQUIRED' },
  )
  await assert.rejects(t.addStudentInvolvement(link), {
    code: 'CORRECTION_REQUIRED',
  })
  same(
    await queries.getIncidentLessonOptions({
      ...selection,
      q: 'read',
      selectedId: 'lesson-1',
    }),
    expected.options,
  )
  await assert.rejects(t.configureDisciplinaryAction(action), { status: 403 })
  same(await commands.configureDisciplinaryAction(action), expected.configured)
  await assert.rejects(
    commands.resolveIncidentWithOutcomes({
      ...outcome,
      involvedStudents: [
        ...outcome.involvedStudents,
        ...outcome.involvedStudents,
      ],
    }),
    { code: 'DUPLICATE_STUDENT_IN_RESOLVE' },
  )
  await assert.rejects(
    commands.resolveIncidentWithOutcomes({
      ...outcome,
      sanctions: [
        sanction,
        { ...sanction, id: 'invalid', disciplinaryActionId: 'unknown' },
      ],
    }),
    { status: 403 },
  )
  assert.equal(
    (await entities.studentDisciplinaryActions.count({ incidentId })).count,
    0,
  )
  same(await tq.getTeacherIncidentDetail(selected), expected.detail)
  const resolved = await commands.resolveIncidentWithOutcomes(outcome)
  same(resolved, expected.resolved)
  await assert.rejects(commands.resolveIncidentWithOutcomes(outcome), {
    code: 'INCIDENT_ALREADY_RESOLVED',
  })
  same(await queries.getIncidentSanctions({ incidentId }), expected.sanctions)
  const request = {
    requestId: 'incident-correction',
    expectedVersion: 4,
    reason: 'Check',
    proposal: { ...edit.proposal, title: 'Reading together' },
  }
  const correction = await t.requestTeacherCorrection(request)
  const correctionId = correction.id
  pair(correctionId, expected.correction.id, 'request')
  same(correction, expected.correction)
  same(await queries.getTeacherCorrection({ correctionId }), expected.review)
  same(
    await queries.listTeacherCorrections({ workflow: 'discipline' }),
    expected.queue,
  )
  same(
    await commands.approveTeacherCorrection({
      requestId: 'confirm-case',
      correctionId,
      expectedVersion: 0,
    }),
    expected.accepted,
  )
  const after = await tq.getTeacherIncidentDetail(selected)
  same(after, expected.after)
  for (const [resource, baseline] of [
    [
      entities.incidents,
      { ...resolved.incident, title: request.proposal.title },
    ],
    [entities.disciplinaryActions, expected.configured],
    [entities.studentIncidentInvolvements, expected.participant],
    [entities.studentDisciplinaryActions, expected.resolved.sanctions[0]],
  ] as const) {
    const id = baseline.id
    same(await resource.get(id), baseline)
    same(await resource.one({ id }), baseline)
    same(await resource.list({ id }), [baseline])
    assert.equal((await resource.count({ id })).count, 1)
  }
  await assert.rejects(commands.removeIncident({ incidentId }), {
    code: 'INCIDENT_HAS_DEPENDENCIES',
  })
  const next = { ...incident, id: 'extra' }
  const extra = await commands.recordIncident(next)
  assert.equal(extra.status, 'open')
  assert.equal(
    (
      await commands.updateIncident({
        incidentId: extra.id,
        title: 'Revised',
        lessonSessionId: null,
      })
    ).title,
    'Revised',
  )
  await commands.addStudentInvolvement({
    ...link,
    id: 'other-link',
    incidentId: extra.id,
  })
  const applied = await commands.applyDisciplinaryAction({
    ...sanction,
    id: 'second-award',
    schoolId: incident.schoolId,
    incidentId: extra.id,
  })
  const change = {
    studentDisciplinaryActionId: applied.id,
    status: 'completed' as const,
  }
  assert.equal(
    (await commands.updateStudentDisciplinaryActionStatus(change)).status,
    'completed',
  )
  await assert.rejects(
    commands.updateStudentDisciplinaryActionStatus({
      ...change,
      status: 'active',
    }),
    { code: 'DISCIPLINARY_ACTION_STATUS_FINAL' },
  )
  assert.equal(
    (await commands.resolveIncident({ incidentId: extra.id })).resolutionNotes,
    'Resolved',
  )
  await commands.recordIncident({ ...incident, id: 'delete-me' })
  await commands.removeIncident({ incidentId: 'delete-me' })
  await commands.configureDisciplinaryAction({
    id: 'obsolete',
    name: 'Discontinued',
  })
  await commands.removeDisciplinaryAction({ disciplinaryActionId: 'obsolete' })
  const dashboard = await queries.getSchoolOverview({
    schoolId: 'eden',
    academicYearId: 'y1',
    referenceDate: '2026-12-25',
    academicPeriodId: 'p1',
  })
  assert.equal(dashboard.kpis.openIncidentCount, 0)
  assert.equal(dashboard.areaHealth.schoolLife.unresolvedDisciplineCount, 1)
  assert.equal(dashboard.classRiskRows[0].riskLevel, 'normal')
  console.log(
    'PASS Teacher and Staff incidents, replay, transactional outcomes, review and locked history compared with TypeScript',
  )
}
