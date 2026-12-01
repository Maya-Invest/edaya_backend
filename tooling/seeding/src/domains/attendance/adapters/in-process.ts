import type { AttendanceStatus } from '@edaya/core'
import type { SeedApplication } from '../../../support/types'
import type { AttendanceSeedPort } from '../port'
import { AttendanceJustificationStatus, AttendanceRecord, AttendanceSheet, attendanceSheetId, AttendanceSheetKind, AttendanceSheetStatus } from '@edaya/core'
import { createInProcessSeedService } from '../../../support/in-process-seed-service'
import { withSeedPortError } from '../../../support/seed-port-error'

export function createInProcessAttendanceSeedPort(
  application: SeedApplication,
): AttendanceSeedPort {
  const service = createInProcessSeedService(application, 'dev-attendance-seed')
  const repositories = application.repositories

  // The fixture installer writes submitted calls directly: the shared attendance commands are for people, and
  // fixture ids keep pending-justification references stable. Unlisted pupils on the roster are not recorded.
  async function writeSubmittedCall(sheet: AttendanceSheet, marks: ReadonlyArray<{ id: string, studentId: string, status: AttendanceStatus }>): Promise<void> {
    const entries = marks.map(mark => ({ studentId: mark.studentId, status: mark.status }))
    const submittedAt = new Date()
    await repositories.attendanceSheets.save(new AttendanceSheet({ ...sheet.data, status: AttendanceSheetStatus.Submitted, version: 1, draftEntries: entries, rosterStudentIds: entries.map(entry => entry.studentId), submittedAt, submittedBy: 'fixture-seed', updatedAt: submittedAt }))
    await repositories.attendance.batchSave(marks.map(mark => new AttendanceRecord({ id: mark.id, schoolId: sheet.schoolId, sheetId: sheet.id, studentId: mark.studentId, status: mark.status, createdBy: 'fixture-seed' })))
  }

  return {
    ensureLessonSession: input => withSeedPortError('attendance.ensureLessonSession', async () => {
      await service.schedulingWorkflow.createSchedule({
        id: input.scheduleId,
        schoolId: input.schoolId,
        classGroupId: input.classGroupId,
        classSubjectId: input.classSubjectId,
        title: input.title,
        isRecurring: false,
        specificDate: new Date(`${input.date}T12:00:00.000Z`),
        startTime: input.startTime,
        endTime: input.endTime,
      })
      await service.schedulingWorkflow.materializeSchedule({ scheduleId: input.scheduleId })
      const lessonSessionId = `${input.scheduleId}:${input.date}`
      const lessonSession = await application.repositories.lessonSessions.findById(lessonSessionId)
      if (!lessonSession) {
        throw new Error(`Failed to materialize lesson session for schedule ${input.scheduleId} on ${input.date}`)
      }
      return { lessonSessionId: lessonSession.id }
    }),
    recordLessonCall: (lessonSessionId, marks) => withSeedPortError('attendance.recordLessonCall', async () => {
      const lesson = await repositories.lessonSessions.findById(lessonSessionId)
      if (!lesson)
        throw new Error(`Lesson session ${lessonSessionId} was not materialized`)
      const sheet = new AttendanceSheet({ id: attendanceSheetId({ kind: AttendanceSheetKind.Lesson, lessonSessionId }), schoolId: lesson.schoolId, classGroupId: lesson.classGroupId, kind: AttendanceSheetKind.Lesson, lessonSessionId, date: lesson.startsAt })
      await writeSubmittedCall(sheet, marks)
    }),
    recordClassDailyAttendance: input => withSeedPortError('attendance.recordClassDailyAttendance', async () => {
      const group = await repositories.classGroups.findById(input.classGroupId)
      if (!group)
        throw new Error(`Class group ${input.classGroupId} does not exist`)
      const sheet = new AttendanceSheet({ id: attendanceSheetId({ kind: AttendanceSheetKind.Daily, classGroupId: group.id, date: input.date }), schoolId: group.schoolId, classGroupId: group.id, kind: AttendanceSheetKind.Daily, date: input.date })
      await writeSubmittedCall(sheet, Object.entries(input.attendanceByStudent).map(([studentId, status]) => ({ id: `${studentId}-${sheet.id}`, studentId, status })))
    }),
    markJustificationPending: (mark, fallbackReason) =>
      withSeedPortError('attendance.markJustificationPending', async () => {
        const existing = await application.repositories.attendance.findById(mark.recordId)
        if (!existing) {
          return
        }
        await service.baseService.entities.attendance.save(existing.copyWith({
          justificationStatus: AttendanceJustificationStatus.Pending,
          reason: existing.reason ?? fallbackReason,
        }))
      }),
  }
}
