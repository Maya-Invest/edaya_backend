import assert from 'node:assert/strict'
import type { createSchoolClient } from '../../edaya_frontend/.generated/api-client/src/index'
type Client = ReturnType<typeof createSchoolClient>
export async function verifyRegister(
  staff: Client,
  teacher: Client,
  studentId: string,
) {
  const { attendance, attendanceSheets } = staff.entities
  const { queries, commands } = staff
  const day = '2026-09-17'
  const occurrence = { kind: 'daily' as const, date: day, classGroupId: 'a' }
  const sheet = await teacher.commands.submitAttendance({
    requestId: 'review-absence',
    expectedVersion: 0,
    occurrence,
    entries: [
      {
        studentId,
        status: 'absent',
        notes: 'note',
        teacherExplanation: 'private',
      },
    ],
  })
  assert.deepEqual(await attendanceSheets.get(sheet.id), sheet)
  const filter = { id: sheet.id }
  assert.deepEqual(await attendanceSheets.one(filter), sheet)
  assert.equal((await attendanceSheets.count(filter)).count, 1)
  assert.ok(
    (await attendanceSheets.list({ classGroupId: 'a', kind: 'daily' })).some(
      (row) => row.id === sheet.id,
    ),
  )
  const rows = await attendance.list({ sheetId: { $in: [sheet.id] } })
  assert.equal(rows.length, 1)
  const record = rows[0]
  assert.ok(!('teacherExplanation' in record))
  assert.ok(!('workflowVersion' in record))
  assert.deepEqual(await attendance.get(record.id), record)
  assert.deepEqual(
    await attendance.one({ sheetId: sheet.id, studentId }),
    record,
  )
  assert.equal(
    (await attendance.count({ sheetId: sheet.id, status: 'absent' })).count,
    1,
  )
  const mark = { attendanceId: record.id, studentId, reason: 'sick' }
  const request = await commands.requestAttendanceJustification(mark)
  assert.equal(request.justificationStatus, 'pending')
  const revise = {
    studentId,
    attendanceId: sheet.id.replace('daily:', ''),
    decision: 'excused' as const,
    reason: 'Checked',
    notes: null,
  }
  await assert.rejects(teacher.commands.reviewAttendanceJustification(revise), {
    status: 403,
  })
  await assert.rejects(
    commands.reviewAttendanceJustification({
      ...revise,
      lessonSessionId: 'workshop',
    }),
    { code: 'ATTENDANCE_ANCHOR_REQUIRED' },
  )
  const review = await commands.reviewAttendanceJustification(revise)
  assert.equal(review.justificationStatus, 'excused')
  assert.equal(review.justifiedByStaffId, 'staff-id')
  assert.ok(!('notes' in review))
  assert.deepEqual(await attendance.get(record.id), review)
  await assert.rejects(commands.reviewAttendanceJustification(revise), {
    code: 'JUSTIFICATION_ALREADY_REVIEWED',
  })
  const history = await queries.getStudentAttendanceHistory({
    studentId,
    limit: 1,
  })
  assert.ok(history.nextCursor)
  const after = await queries.getStudentAttendanceHistory({
    studentId,
    limit: 100,
    cursor: history.nextCursor!,
  })
  const combined = await queries.getStudentAttendanceHistory({ studentId })
  assert.deepEqual([...history.items, ...after.items], combined.items)
  assert.equal(history.absent, combined.absent)
  assert.equal(combined.late, 2)
  assert.deepEqual(
    combined.items.find((row) => row.id === record.id),
    {
      id: record.id,
      eventKind: 'daily',
      status: 'absent',
      time: null,
      label: null,
      date: day,
    },
  )
  await assert.rejects(
    queries.getStudentAttendanceHistory({
      studentId: 's3',
      cursor: history.nextCursor!,
    }),
    { status: 400 },
  )
  await assert.rejects(
    teacher.queries.getStudentAttendanceHistory({ studentId }),
    { status: 403 },
  )
  const proposal = {
    workflow: 'attendance' as const,
    targetId: record.id,
    notes: null,
    teacherExplanation: 'Updated',
    status: 'present' as const,
  }
  const change = await teacher.commands.requestTeacherCorrection({
    requestId: 'change-reviewed',
    reason: 'in class',
    expectedVersion: 1,
    proposal,
  })
  assert.deepEqual(change.consequences, ['supersede_attendance_justification'])
  const decision = {
    correctionId: change.id,
    requestId: 'confirm',
    expectedVersion: 0,
  }
  await assert.rejects(commands.approveTeacherCorrection(decision), {
    code: 'CORRECTION_CONFIRM_CONSEQUENCES',
  })
  await commands.approveTeacherCorrection({
    ...decision,
    confirmConsequences: true,
  })
  const corrected = await attendance.get(record.id)
  assert.equal(corrected.justificationStatus, 'none')
  assert.ok(!('justifiedAt' in corrected))
  assert.ok(!('reason' in corrected))
  console.log(
    'PASS Staff attendance history, scoped records and sheets, justification review and confirmation before superseding a decision',
  )
}
