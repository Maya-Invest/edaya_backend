import { ActorAssuranceLevel, AuthorizationError, createStaffActorMetadata, createTeacherActorMetadata } from '@edaya/authorization'
import { AcademicYear, AttendanceJustificationStatus, AttendanceMode, AttendanceSheetStatus, AttendanceStatus, ClassGroup, LessonSession, Permission, StaffMember, StaffPermissionAssignment, StudentSubjectEnrollment, Teacher, TeacherAssignment, TeacherAssignmentKind, withShortName } from '@edaya/core'
import { describe, expect, test } from 'bun:test'
import { createReportCardContext } from './report-card-workflow-context'

const DAY = 86_400_000

/** One class (cg1, pupil stu1) with a subject teacher, a staff registrar and a staff reviewer. */
async function fixture() {
  const f = await createReportCardContext()
  const now = new Date()
  const year = (await f.repositories.academicYears.findById('ay1'))!
  await f.repositories.academicYears.save(new AcademicYear(withShortName({ ...year.data, endDate: new Date(now.getTime() + DAY) })))
  for (const row of await f.repositories.subjectEnrollments.list({ studentClassEnrollmentId: 'enr1' }))
    await f.repositories.subjectEnrollments.save(new StudentSubjectEnrollment({ ...row.data, endedAt: new Date(now.getTime() + DAY) }))
  await f.repositories.lessonSessions.save(new LessonSession({ id: 'call', schoolId: 'sch1', classGroupId: 'cg1', classSubjectId: 'cs1', displayLabel: 'Math', startsAt: new Date(now.getTime() - 60_000), endsAt: new Date(now.getTime() + 3_600_000) }))

  await f.repositories.teachers.save(new Teacher({ id: 'teacher1', schoolId: 'sch1', firstName: 'Ada', lastName: 'Teacher', subjectId: 'teacher-subject' }))
  await f.repositories.teacherAssignments.save(new TeacherAssignment({ id: 'subject', teacherId: 'teacher1', academicYearId: 'ay1', classGroupId: 'cg1', classSubjectId: 'cs1', kind: TeacherAssignmentKind.Subject }))
  const teacher = f.forActor(createTeacherActorMetadata({ schoolId: 'sch1', teacherId: 'teacher1', subjectId: 'teacher-subject', academicYearId: 'ay1', requestId: 'teacher', authenticatedAt: now, assuranceLevel: ActorAssuranceLevel.Verified }))

  const staff = async (id: string, permission: Permission) => {
    await f.repositories.staffMembers.save(new StaffMember({ id, schoolId: 'sch1', firstName: id, lastName: 'Staff', subjectId: `${id}-subject` }))
    await f.repositories.staffPermissionAssignments.save(new StaffPermissionAssignment({ id: `${id}-${permission}`, schoolId: 'sch1', staffId: id, academicYearId: 'ay1', permission, scopes: [{ kind: 'class_group', classGroupId: 'cg1' }] }))
    return f.forActor(createStaffActorMetadata({ schoolId: 'sch1', staffMemberId: id, subjectId: `${id}-subject`, academicYearId: 'ay1', requestId: id, authenticatedAt: now, assuranceLevel: ActorAssuranceLevel.Verified }))
  }
  const registrar = await staff('registrar', Permission.ATTENDANCE_RECORD)
  const reviewer = await staff('reviewer', Permission.ATTENDANCE_VALIDATE)
  return { ...f, teacher, registrar, reviewer }
}

const lesson = { kind: 'lesson' as const, lessonSessionId: 'call' }

describe('shared attendance call', () => {
  test('staff take a lesson call with the same commands as teachers', async () => {
    const f = await fixture()
    const opened = await f.registrar.getAttendanceCall({ occurrence: lesson })
    expect(opened).toMatchObject({ key: 'lesson:call', version: 0, submitted: false })
    const roster = opened.students.map(s => s.id)
    expect(roster).toContain('stu1')

    const draft = await f.registrar.attendanceWorkflow.saveDraft({ requestId: 'draft', expectedVersion: 0, occurrence: lesson, entries: [{ studentId: 'stu1', status: 'absent' }] })
    expect(draft).toMatchObject({ id: 'lesson:call', status: AttendanceSheetStatus.Draft, version: 1 })
    expect(await f.repositories.attendance.count({ sheetId: 'lesson:call' })).toBe(0)

    const submission = { requestId: 'submit', expectedVersion: 1, occurrence: lesson, entries: roster.map(studentId => ({ studentId, status: 'present' as const })) }
    const sheet = await f.registrar.attendanceWorkflow.submit(submission)
    expect(sheet).toMatchObject({ status: AttendanceSheetStatus.Submitted, version: 2, submittedBy: 'registrar' })
    // A retried request replays its result instead of failing as already submitted.
    expect(await f.registrar.attendanceWorkflow.submit(submission)).toMatchObject({ id: 'lesson:call', version: 2 })
    expect(await f.repositories.attendance.count({ sheetId: 'lesson:call' })).toBe(roster.length)

    // Teachers see the same call, and must now go through corrections.
    expect(await f.teacher.getAttendanceCall({ occurrence: lesson })).toMatchObject({ submitted: true, version: 2 })
    await expect(f.teacher.attendanceWorkflow.saveDraft({ requestId: 'late-draft', expectedVersion: 2, occurrence: lesson, entries: [] })).rejects.toMatchObject({ code: 'CORRECTION_REQUIRED' })
  })

  test('only staff who validate attendance correct a submitted mark directly', async () => {
    const f = await fixture()
    const { students } = await f.teacher.getAttendanceCall({ occurrence: lesson })
    await f.teacher.attendanceWorkflow.submit({ requestId: 'submit', expectedVersion: 0, occurrence: lesson, entries: students.map(s => ({ studentId: s.id, status: 'absent' as const })) })
    const record = (await f.repositories.attendance.findOne({ sheetId: 'lesson:call', studentId: 'stu1' }))!
    await f.repositories.attendance.save(record.copyWith({ justificationStatus: AttendanceJustificationStatus.Excused, reason: 'Doctor', justifiedAt: new Date(), justifiedByStaffId: 'reviewer' }))
    const correction = { requestId: 'correct', recordId: record.id, expectedVersion: 1, status: 'present' as const, reason: 'Arrived before the register closed' }

    await expect(f.teacher.attendanceWorkflow.correctMark(correction)).rejects.toBeInstanceOf(AuthorizationError)
    await expect(f.registrar.attendanceWorkflow.correctMark(correction)).rejects.toBeInstanceOf(AuthorizationError)
    await expect(f.reviewer.attendanceWorkflow.correctMark({ ...correction, requestId: 'stale', expectedVersion: 0 })).rejects.toMatchObject({ code: 'ATTENDANCE_VERSION_CONFLICT' })
    await expect(f.reviewer.attendanceWorkflow.correctMark({ ...correction, requestId: 'same', status: 'absent' })).rejects.toMatchObject({ code: 'CORRECTION_UNCHANGED' })

    const result = await f.reviewer.attendanceWorkflow.correctMark(correction)
    expect(result.version).toBe(2)
    expect(result.record).toMatchObject({ status: AttendanceStatus.Present, justificationStatus: AttendanceJustificationStatus.None, correctedByStaffId: 'reviewer' })
    const state = await f.repositories.teacherCorrections.state('sch1', 'attendance', record.id)
    expect(state?.history.map(h => h.action)).toEqual(['initial_submission', 'staff_corrected'])
    expect(state?.payload).toMatchObject({ reason: correction.reason })

    // A pending teacher request must be decided before staff change the mark again.
    await f.teacher.teacherCorrectionsWorkflow.request({ requestId: 'request', expectedVersion: 2, reason: 'Was late', proposal: { workflow: 'attendance', targetId: record.id, status: 'late', notes: null, teacherExplanation: null } })
    await expect(f.reviewer.attendanceWorkflow.correctMark({ ...correction, requestId: 'again', expectedVersion: 2, status: 'absent' })).rejects.toMatchObject({ code: 'CORRECTION_PENDING' })
  })

  test('staff submit a class daily call by class and day', async () => {
    const f = await fixture()
    const group = (await f.repositories.classGroups.findById('cg1'))!
    await f.repositories.classGroups.save(new ClassGroup(withShortName({ ...group.data, attendanceMode: AttendanceMode.Daily })))
    const daily = { kind: 'daily' as const, classGroupId: 'cg1', date: new Date() }
    const { students, key } = await f.registrar.getAttendanceCall({ occurrence: daily })
    expect(key).toBe(`daily:cg1:${daily.date.toISOString().slice(0, 10)}`)
    const sheet = await f.registrar.attendanceWorkflow.submit({ requestId: 'daily', expectedVersion: 0, occurrence: daily, entries: students.map(s => ({ studentId: s.id, status: 'present' as const })) })
    expect(sheet).toMatchObject({ id: key, kind: 'daily', status: AttendanceSheetStatus.Submitted })
    expect(await f.repositories.attendance.count({ sheetId: key })).toBe(students.length)
  })

  test('a class takes calls in its own attendance mode only', async () => {
    const f = await fixture()
    const daily = { kind: 'daily' as const, classGroupId: 'cg1', date: new Date() }
    // cg1 records per lesson: a daily call is refused, while reading it stays possible.
    const { students } = await f.registrar.getAttendanceCall({ occurrence: daily })
    const entries = students.map(s => ({ studentId: s.id, status: 'present' as const }))
    await expect(f.registrar.attendanceWorkflow.saveDraft({ requestId: 'daily-draft', expectedVersion: 0, occurrence: daily, entries })).rejects.toMatchObject({ code: 'ATTENDANCE_MODE_MISMATCH' })

    const group = (await f.repositories.classGroups.findById('cg1'))!
    await f.repositories.classGroups.save(new ClassGroup(withShortName({ ...group.data, attendanceMode: AttendanceMode.Daily })))
    await expect(f.teacher.attendanceWorkflow.submit({ requestId: 'lesson-submit', expectedVersion: 0, occurrence: lesson, entries })).rejects.toMatchObject({ code: 'ATTENDANCE_MODE_MISMATCH' })
    expect(await f.repositories.attendanceSheets.findById('lesson:call')).toBeUndefined()
    expect(await f.repositories.attendanceSheets.findById(`daily:cg1:${daily.date.toISOString().slice(0, 10)}`)).toBeUndefined()
  })
})
