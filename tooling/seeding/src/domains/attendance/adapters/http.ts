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

  async function classGroupOf(occurrence: Occurrence): Promise<string> {
    if (occurrence.kind === 'daily')
      return occurrence.classGroupId
    const lesson = await postEntityFindOne(requestOptions, 'lessonSessions', { id: occurrence.lessonSessionId }) as { classGroupId?: string } | undefined
    if (!lesson?.classGroupId)
      throw new Error(`Lesson session ${occurrence.lessonSessionId} was not materialized`)
    return lesson.classGroupId
  }

  // One shared call per occurrence: listed pupils keep their mark, the rest of the roster is present.
  // A class takes calls in its own attendance mode only, so history in the other mode (a class that
  // changed mode during the year) is taken with the class briefly switched, then restored.
  async function submitCall(occurrence: Occurrence, statusByStudent: Readonly<Record<string, string>>, requestId: string): Promise<void> {
    const call = await postCoreQuery(requestOptions, 'getAttendanceCall', { occurrence }) as { version: number, submitted: boolean, students: Array<{ id: string }> }
    if (call.submitted)
      return
    const entries = call.students.map(student => ({ studentId: student.id, status: statusByStudent[student.id] ?? 'present' }))
    const classGroupId = await classGroupOf(occurrence)
    const group = await postEntityFindOne(requestOptions, 'classGroups', { id: classGroupId }) as { attendanceMode?: string } | undefined
    const mode = occurrence.kind === 'daily' ? 'daily' : 'session'
    const declared = group?.attendanceMode ?? 'session'
    if (declared !== mode)
      await postCoreCommand(requestOptions, 'updateClassGroupConfiguration', { classGroupId, attendanceMode: mode })
    try {
      await postCoreCommand(requestOptions, 'submitAttendance', { requestId, expectedVersion: call.version, occurrence, entries })
    }
    finally {
      if (declared !== mode)
        await postCoreCommand(requestOptions, 'updateClassGroupConfiguration', { classGroupId, attendanceMode: declared })
    }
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
