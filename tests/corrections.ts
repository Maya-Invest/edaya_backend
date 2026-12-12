import assert from 'node:assert/strict'
import type { createSchoolClient } from '../../edaya_frontend/.generated/api-client/src/index'
import {
  propose,
  revision,
  register,
  attendanceChange,
} from './correction-data'
type Client = ReturnType<typeof createSchoolClient>
export async function verifyCorrections(
  staff: Client,
  teacher: Client,
  expected: any,
  studentId: string,
) {
  const { queries, commands } = teacher
  const identities = new Map<string, string>()
  function same(value: any, baseline: any) {
    const normalized = (v: any) =>
      JSON.parse(
        JSON.stringify(v, (key, item) => {
          if (
            [
              'at',
              'createdAt',
              'updatedAt',
              'decidedAt',
              'correctedAt',
            ].includes(key)
          )
            return 'time'
          if (identities.has(item)) return identities.get(item)
          if (item === studentId || item === 's1') return 'student'
          if (item === 'Ben Test' || item === 'Ann Test') return 'pupil'
          if (item === 'Ben' || item === 'Ann') return 'name'
          return item
        }),
      )
    assert.deepEqual(normalized(value), normalized(baseline))
  }
  function paired(left: string, right: string, role: string) {
    assert.ok(left && right)
    identities.set(left, role)
    identities.set(right, role)
  }
  const submitted = await commands.requestTeacherCorrection(propose)
  paired(submitted.id, expected.submitted.id, 'change')
  paired(
    submitted.authorSubjectId,
    expected.submitted.authorSubjectId,
    'teacher',
  )
  same(submitted, expected.submitted)
  const correctionId = submitted.id
  const approve = { requestId: 'approve', correctionId, expectedVersion: 1 }
  const revised = await commands.reviseTeacherCorrection(revision(correctionId))
  same(revised, expected.revised)
  assert.deepEqual(await commands.requestTeacherCorrection(propose), submitted)
  await assert.rejects(
    commands.requestTeacherCorrection({ ...propose, requestId: 'second' }),
    { code: 'CORRECTION_PENDING' },
  )
  await assert.rejects(
    commands.reviseTeacherCorrection({
      ...revision(correctionId),
      requestId: 'stale',
    }),
    { code: 'CORRECTION_VERSION_CONFLICT' },
  )
  await assert.rejects(commands.approveTeacherCorrection(approve), {
    status: 403,
  })
  await assert.rejects(queries.listTeacherCorrections({}), { status: 403 })
  await assert.rejects(staff.commands.withdrawTeacherCorrection(approve), {
    status: 403,
  })
  const detail = await staff.queries.getTeacherCorrection({ correctionId })
  paired(
    detail.history[1].subjectId,
    expected.detail.history[1].subjectId,
    'staff',
  )
  same(detail, expected.detail)
  same(await queries.getTeacherCorrection({ correctionId }), expected.author)
  same(
    await staff.queries.listTeacherCorrections({ workflow: 'logbook' }),
    expected.queue,
  )
  const approved = await staff.commands.approveTeacherCorrection(approve)
  same(approved, expected.approved)
  assert.deepEqual(
    await staff.commands.approveTeacherCorrection(approve),
    approved,
  )
  same(
    await queries.getTeacherWorkflowState({ proposal: propose.proposal }),
    expected.result,
  )
  const receipt = await queries.getTeacherWorkflowState({
    proposal: propose.proposal,
    legacyReceipt: { command: 'requestTeacherCorrection', body: propose },
  })
  assert.equal(receipt.delivered, true)
  const book = await staff.queries.getClassLogbook({
    classGroupId: 'a',
    classSubjectId: 'literature-a',
  })
  assert.equal(book.classSubjectsRaw[0].completedPercentage, 38)
  assert.equal(book.classSubjectProgressRaw.length, 1)
  const mark = (await queries.getAttendanceCall({ occurrence: register }))
    .records[0]
  paired(mark.id, expected.mark.id, 'mark')
  const { pendingCorrection, ...original } = mark
  assert.ok(pendingCorrection)
  same(original, expected.mark)
  const input = attendanceChange(mark.id)
  const requested = await commands.requestTeacherCorrection(input)
  assert.deepEqual(requested, pendingCorrection)
  paired(requested.id, expected.ask.id, 'attendance-change')
  same(requested, expected.ask)
  same(
    await queries.getTeacherWorkflowState({ proposal: input.proposal }),
    expected.official,
  )
  const call = await queries.getAttendanceCall({ occurrence: register })
  assert.equal(call.version, 2)
  same(call.records, expected.pending.records)
  assert.equal(
    (await staff.queries.getAttendanceCall({ occurrence: register })).records[0]
      .pendingCorrection,
    undefined,
  )
  const manual = {
    recordId: mark.id,
    expectedVersion: 1,
    status: 'late' as const,
    requestId: 'manual',
    reason: 'Register checked',
  }
  await assert.rejects(staff.commands.correctAttendanceMark(manual), {
    code: 'CORRECTION_PENDING',
  })
  const accepted = await staff.commands.approveTeacherCorrection({
    requestId: 'accept',
    correctionId: requested.id,
    expectedVersion: 0,
  })
  same(accepted, expected.accepted)
  same(
    await queries.getTeacherWorkflowState({ proposal: input.proposal }),
    expected.applied,
  )
  const applied = await queries.getAttendanceCall({ occurrence: register })
  assert.equal(applied.version, 2)
  same(applied.records, expected.call.records)
  same(applied.entries, expected.call.entries)
  const edit = { ...manual, expectedVersion: 2 }
  const result = await staff.commands.correctAttendanceMark(edit)
  assert.equal(result.version, 3)
  assert.equal(result.record.status, 'late')
  assert.deepEqual(await staff.commands.correctAttendanceMark(edit), result)
  for (const key of ['withdraw', 'reject']) {
    const row = await commands.requestTeacherCorrection({
      ...input,
      expectedVersion: 3,
      requestId: key,
    })
    const payload = { requestId: key, correctionId: row.id, expectedVersion: 0 }
    const decided =
      key === 'withdraw'
        ? await commands.withdrawTeacherCorrection(payload)
        : await staff.commands.rejectTeacherCorrection({
            ...payload,
            reason: 'Checked',
          })
    assert.equal(decided.status, key === 'withdraw' ? 'withdrawn' : 'rejected')
  }
  console.log(
    'PASS logbook and attendance corrections, queue, history, review scopes, withdrawal, rejection, replay and official versions',
  )
  const occurredAt = new Date().toISOString()
  const occurrence = {
    kind: 'daily' as const,
    classGroupId: 'a',
    date: occurredAt.slice(0, 10),
  }
  await commands.submitAttendance({
    requestId: 'today',
    expectedVersion: 0,
    occurrence,
    entries: [{ studentId, status: 'absent' }],
  })
  const current = (await queries.getAttendanceCall({ occurrence })).records[0]
  const arrival = {
    requestId: 'arrival',
    recordId: current.id,
    expectedVersion: 1,
    occurredAt,
  }
  const arrived = await commands.recordAttendanceArrival(arrival)
  assert.equal(arrived.record.status, 'late')
  assert.deepEqual(await commands.recordAttendanceArrival(arrival), arrived)
  const depart = { ...arrival, requestId: 'departure', expectedVersion: 2 }
  await assert.rejects(
    commands.recordAttendanceDeparture({
      ...depart,
      occurredAt: '2025-01-01T00:00:00Z',
    }),
    { code: 'ATTENDANCE_DEPARTURE_OUTSIDE_WINDOW' },
  )
  const left = await commands.recordAttendanceDeparture(depart)
  assert.deepEqual(left, { version: 3, departedAt: occurredAt })
  assert.deepEqual(await commands.recordAttendanceDeparture(depart), left)
  assert.equal(
    (await queries.getAttendanceCall({ occurrence })).records[0].departedAt,
    occurredAt,
  )
  await assert.rejects(
    commands.recordAttendanceDeparture({
      ...depart,
      expectedVersion: 3,
      requestId: 'again',
    }),
    { code: 'ATTENDANCE_DEPARTURE_NOT_APPLICABLE' },
  )
  console.log('PASS late arrival, departure, window checks and retries')
}
