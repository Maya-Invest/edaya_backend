import type { AttendanceStatus } from '@edaya/core'

export interface AttendanceLessonSessionSeedInput {
  scheduleId: string
  schoolId: string
  classGroupId: string
  classSubjectId: string
  title: string
  date: string
  startTime: string
  endTime: string
}

export interface AttendanceSeedRecord {
  id: string
  studentId: string
  lessonSessionId: string
  status: AttendanceStatus
}

export interface AttendanceClassDailySeedInput {
  classGroupId: string
  date: Date
  attendanceByStudent: Record<string, AttendanceStatus>
}

/** A seeded mark, identified the way both adapters can find it again: by its lesson and pupil. */
export interface AttendanceSeedMarkRef {
  recordId: string
  lessonSessionId: string
  studentId: string
}

export interface AttendanceSeedPort {
  ensureLessonSession: (input: AttendanceLessonSessionSeedInput) => Promise<{ lessonSessionId: string }>
  /** Takes one lesson call: the listed marks, and present for the rest of the roster. */
  recordLessonCall: (lessonSessionId: string, marks: readonly AttendanceSeedRecord[]) => Promise<void>
  recordClassDailyAttendance: (input: AttendanceClassDailySeedInput) => Promise<void>
  markJustificationPending: (mark: AttendanceSeedMarkRef, fallbackReason: string) => Promise<void>
}
