import { AttendanceRecord, AttendanceSheet, AttendanceSheetKind, AttendanceSheetStatus, AttendanceStatus, LessonSession, Permission, StaffPermissionAssignment, Student } from '@edaya/core'
import { expect, test } from 'bun:test'
import { useNativePolicyApps } from '../support/native-policy-app'

const createNativePolicyApp = useNativePolicyApps()

async function list(app: { request: (path: string, init: RequestInit) => Response | Promise<Response> }, body: unknown) {
  const response = await app.request('/core/entities/attendance/list', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) })
  expect(response.status).toBe(200)
  return await response.json() as Array<Record<string, unknown>>
}

// Mobile builds released before the sheet model filter records by lesson and read `date` and `lessonSessionId` from them.
test('attendance record reads keep the pre-sheet lesson filter and fields', async () => {
  const { app, repositories } = await createNativePolicyApp()
  await repositories.staffPermissionAssignments.save(new StaffPermissionAssignment({ id: 'read-attendance', schoolId: 'school-a', staffId: 'staff-a', academicYearId: 'year-a', permission: Permission.ATTENDANCE_READ, scopes: [{ kind: 'class_group', classGroupId: 'class-a' }] }))
  const startsAt = new Date('2026-03-02T08:00:00Z')
  await repositories.lessonSessions.save(new LessonSession({ id: 'lesson-a', schoolId: 'school-a', classGroupId: 'class-a', classSubjectId: 'math-a', displayLabel: 'Math', startsAt, endsAt: new Date('2026-03-02T09:00:00Z') }))
  await repositories.attendanceSheets.save(new AttendanceSheet({ id: 'lesson:lesson-a', schoolId: 'school-a', classGroupId: 'class-a', kind: AttendanceSheetKind.Lesson, lessonSessionId: 'lesson-a', date: startsAt, status: AttendanceSheetStatus.Submitted, version: 1, submittedAt: startsAt, submittedBy: 'staff-a' }))
  await repositories.students.save(new Student({ id: 'student-a', schoolId: 'school-a', firstName: 'A', lastName: 'Student' }))
  await repositories.attendance.save(new AttendanceRecord({ id: 'record-a', schoolId: 'school-a', sheetId: 'lesson:lesson-a', studentId: 'student-a', status: AttendanceStatus.Absent }))

  const byLesson = await list(app, { lessonSessionId: 'lesson-a' })
  expect(byLesson.map(row => row.id)).toEqual(['record-a'])
  expect(byLesson[0]).toMatchObject({ sheetId: 'lesson:lesson-a', lessonSessionId: 'lesson-a', date: '2026-03-02T00:00:00.000Z' })
  expect(await list(app, { lessonSessionId: { $in: ['lesson-a', 'lesson-b'] } })).toHaveLength(1)
  expect(await list(app, { lessonSessionId: 'lesson-b' })).toEqual([])

  const byPupil = await list(app, { studentId: 'student-a' })
  expect(byPupil[0]).toMatchObject({ lessonSessionId: 'lesson-a', date: '2026-03-02T00:00:00.000Z' })
  const one = await app.request('/core/entities/attendance/record-a', { method: 'GET' })
  expect(await one.json()).toMatchObject({ id: 'record-a', lessonSessionId: 'lesson-a' })
  const count = await app.request('/core/entities/attendance/count', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ lessonSessionId: 'lesson-a' }) })
  expect(await count.json() as { count: number }).toEqual({ count: 1 })
}, 30_000)
