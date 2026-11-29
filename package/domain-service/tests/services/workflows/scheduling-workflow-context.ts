import type { AttendanceRecordInput, CalendarEventInput, NotificationGatewayPort, ScheduleInput } from '@edaya/core'
import { AcademicYear, AttendanceMode, AttendanceSheet, AttendanceSheetKind, CalendarEvent, ClassGroup, ClassSubject, DayOfWeek, GradeLevel, Guardian, GuardianStudentLink, LessonSession, noOpNotificationGateway, Schedule, ScheduleKind, School, StaffMember, Student, StudentClassEnrollment, Subject, withShortName } from '@edaya/core'
import { lessonMark } from '../../support/attendance-marks'
import { createCurriculumTestApp as createTestApp } from '../../support/create-test-app'
import { seedSubjectParticipation } from '../../support/seed-subject-participation'
import { createTestStaffActor } from '../../support/test-actor'

export async function createSchedulingContext({ classGroupAttendanceMode = AttendanceMode.Daily, existingAttendance, existingDailyAttendance = false, activeEnrollment = true, schedules = [], calendarEvents = [], academicYear = { startDate: new Date('2026-01-01'), endDate: new Date('2026-12-31') }, enforceScheduleConflicts = false, extraLessonSessions = {}, notificationGateway = noOpNotificationGateway }: { classGroupAttendanceMode?: AttendanceMode, existingAttendance?: Omit<AttendanceRecordInput, 'schoolId' | 'sheetId'>, existingDailyAttendance?: boolean, activeEnrollment?: boolean, schedules?: ScheduleInput[], calendarEvents?: CalendarEventInput[], academicYear?: { startDate: Date, endDate: Date }, enforceScheduleConflicts?: boolean, extraLessonSessions?: Record<string, LessonSession>, notificationGateway?: NotificationGatewayPort } = {}) {
  const actor = createTestStaffActor('sch1', 'user1')
  const fixture = await createTestApp(actor, { owner: true, notificationGateway })
  const repositories = fixture.schoolRepositories
  await repositories.schools.save(new School(withShortName({ id: 'sch1', name: 'School', timeZone: 'UTC', ownerSubjectId: actor.subjectId, enforceScheduleConflicts })))
  await repositories.academicYears.save(new AcademicYear(withShortName({ id: 'ay1', schoolId: 'sch1', name: 'Year', ...academicYear, status: 'published' })))
  await repositories.gradeLevels.save(new GradeLevel(withShortName({ id: 'grade1', schoolId: 'sch1', name: 'Grade', shortName: 'G', order: 1 })))
  for (const [id, attendanceMode] of [['cg_daily', classGroupAttendanceMode], ['cg_session', AttendanceMode.Session]] as const) await repositories.classGroups.save(new ClassGroup(withShortName({ id, schoolId: 'sch1', academicYearId: 'ay1', gradeLevelId: 'grade1', name: id, attendanceMode })))
  for (const [id, name] of [['cs1', 'Math'], ['cs2', 'Science lab'], ['cs3', 'History']] as const) {
    await repositories.subjects.save(new Subject(withShortName({ categoryId: 'test-category', gradeLevelId: 'grade1', academicYearId: 'ay1', id: `subj-${id}`, schoolId: 'sch1', name })))
    await repositories.classSubjects.save(new ClassSubject({ id, classGroupId: 'cg_daily', subjectId: `subj-${id}` }))
  }
  for (const input of [{ id: 'sched-1', schoolId: 'sch1', classGroupId: 'cg_daily', classSubjectId: 'cs1', scheduleKind: ScheduleKind.Lesson, title: 'Math', isRecurring: true, dayOfWeek: DayOfWeek.Thursday, startTime: '08:00', endTime: '09:00' }, { id: 'sched-other', schoolId: 'sch1', classGroupId: 'cg_daily', classSubjectId: 'cs2', scheduleKind: ScheduleKind.Lesson, title: 'Science', isRecurring: true, dayOfWeek: DayOfWeek.Thursday, startTime: '08:30', endTime: '09:30' }, ...schedules]) await repositories.schedules.save(new Schedule(input))
  await repositories.lessonSessions.save(new LessonSession({ id: 'ses1', schoolId: 'sch1', classGroupId: 'cg_daily', scheduleId: 'sched-1', classSubjectId: 'cs1', displayLabel: 'Math', startsAt: new Date('2026-05-28T08:00:00Z'), endsAt: new Date('2026-05-28T09:00:00Z') }))
  for (const session of Object.values(extraLessonSessions)) await repositories.lessonSessions.save(session)
  for (const event of calendarEvents) await repositories.calendarEvents.save(new CalendarEvent(event))
  await repositories.students.save(new Student({ id: 'stu1', schoolId: 'sch1', firstName: 'Student', lastName: 'One', subjectId: 'subject:stu1' }))
  await repositories.guardians.save(new Guardian({ id: 'gua1', schoolId: 'sch1', firstName: 'Grace', lastName: 'Hopper', subjectId: 'subject:gua1' }))
  await repositories.guardianLinks.save(new GuardianStudentLink({ id: 'link', schoolId: 'sch1', guardianId: 'gua1', studentId: 'stu1', relationship: 'parent' }))
  await repositories.staffMembers.save(new StaffMember({ id: 'staff1', schoolId: 'sch1', firstName: 'Reviewer', lastName: 'One' }))
  if (activeEnrollment)
    await repositories.enrollments.save(new StudentClassEnrollment({ id: 'enr1', studentId: 'stu1', classGroupId: 'cg_daily', academicYearId: 'ay1', enrollmentIndex: 1, enrolledAt: academicYear.startDate }))
  if (existingDailyAttendance)
    await repositories.attendanceSheets.save(new AttendanceSheet({ id: 'daily:cg_daily:2026-05-28', schoolId: 'sch1', classGroupId: 'cg_daily', kind: AttendanceSheetKind.Daily, date: new Date('2026-05-28') }))
  if (existingAttendance)
    await lessonMark(repositories, 'ses1', existingAttendance)
  await seedSubjectParticipation(repositories)
  return { ...fixture, repositories, service: fixture.app, lessonSessions: repositories.lessonSessions, attendanceSheets: repositories.attendanceSheets }
}
