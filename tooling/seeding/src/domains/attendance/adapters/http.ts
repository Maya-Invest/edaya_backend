import type { HttpSeedClient } from '../../../transport/http/client'
import type { CoreHttpRequestOptions } from '../../../transport/http/core-entity'
import type { AttendanceSeedPort } from '../port'
import { withSeedPortError } from '../../../support/seed-port-error'
import { postCoreCommand, postCoreQuery, postEntityFindOne } from '../../../transport/http/core-entity'

export interface CreateHttpAttendanceSeedPortOptions {
  client: HttpSeedClient
  serviceAccountApiKey?: string
}

export function createHttpAttendanceSeedPort(
  options: CreateHttpAttendanceSeedPortOptions,
): AttendanceSeedPort {
  const requestOptions: CoreHttpRequestOptions = {
    client: options.client,
    serviceAccountApiKey: options.serviceAccountApiKey,
    requestId: 'http-attendance-seed',
  }

  type Occurrence = { kind: 'lesson', lessonSessionId: string } | { kind: 'daily', classGroupId: string, date: Date }

  // One shared call per occurrence: listed pupils keep their mark, the rest of the roster is present.
  async function submitCall(occurrence: Occurrence, statusByStudent: Readonly<Record<string, string>>, requestId: string): Promise<void> {
    const call = await postCoreQuery(requestOptions, 'getAttendanceCall', { occurrence }) as { version: number, submitted: boolean, students: Array<{ id: string }> }
    if (call.submitted)
      return
    const entries = call.students.map(student => ({ studentId: student.id, status: statusByStudent[student.id] ?? 'present' }))
    await postCoreCommand(requestOptions, 'submitAttendance', { requestId, expectedVersion: call.version, occurrence, entries })
  }

  return {
    ensureLessonSession: input => withSeedPortError('attendance.ensureLessonSession', async () => {
      await postCoreCommand(requestOptions, 'createSchedule', {
        id: input.scheduleId,
        schoolId: input.schoolId,
        classGroupId: input.classGroupId,
        classSubjectId: input.classSubjectId,
        title: input.title,
        isRecurring: false,
        specificDate: `${input.date}T12:00:00.000Z`,
        startTime: input.startTime,
        endTime: input.endTime,
      })
      await postCoreCommand(requestOptions, 'materializeSchedule', { scheduleId: input.scheduleId })
      return { lessonSessionId: `${input.scheduleId}:${input.date}` }
    }),
    recordLessonCall: (lessonSessionId, marks) => withSeedPortError('attendance.recordLessonCall', async () => {
      await submitCall({ kind: 'lesson', lessonSessionId }, Object.fromEntries(marks.map(mark => [mark.studentId, mark.status])), `seed-attendance:lesson:${lessonSessionId}`)
    }),
    recordClassDailyAttendance: input => withSeedPortError('attendance.recordClassDailyAttendance', async () => {
      await submitCall({ kind: 'daily', classGroupId: input.classGroupId, date: input.date }, input.attendanceByStudent, `seed-attendance:daily:${input.classGroupId}:${input.date.toISOString().slice(0, 10)}`)
    }),
    markJustificationPending: (mark, fallbackReason) =>
      withSeedPortError('attendance.markJustificationPending', async () => {
        // Submitted records get server ids, so find the mark by its lesson sheet and pupil.
        const existing = await postEntityFindOne(requestOptions, 'attendance', { sheetId: `lesson:${mark.lessonSessionId}`, studentId: mark.studentId }) as { id?: string, reason?: string } | undefined
        if (!existing?.id)
          return
        await postCoreCommand(requestOptions, 'requestAttendanceJustification', {
          studentId: mark.studentId,
          attendanceId: existing.id,
          reason: typeof existing.reason === 'string' ? existing.reason : fallbackReason,
        })
      }),
  }
}
