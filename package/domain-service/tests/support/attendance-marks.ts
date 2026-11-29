import type { AttendanceRecordInput } from '@edaya/core'
import type { SchoolRepositories } from '../../src/ports/school-repositories'
import { AttendanceRecord, AttendanceSheet, attendanceSheetId, AttendanceSheetKind, AttendanceSheetStatus } from '@edaya/core'

type MarkRepositories = Pick<SchoolRepositories, 'attendance' | 'attendanceSheets' | 'lessonSessions'>
type MarkFields = Omit<AttendanceRecordInput, 'schoolId' | 'sheetId'>

async function submittedSheet(repositories: MarkRepositories, sheet: AttendanceSheet): Promise<AttendanceSheet> {
  const existing = await repositories.attendanceSheets.findById(sheet.id)
  if (existing)
    return existing
  const submitted = sheet.copyWith({ status: AttendanceSheetStatus.Submitted, submittedAt: sheet.date, submittedBy: 'test' })
  await repositories.attendanceSheets.save(submitted)
  return submitted
}

/** Saves a mark on a lesson's submitted call, creating the call when needed. */
export async function lessonMark(repositories: MarkRepositories, lessonSessionId: string, fields: MarkFields): Promise<AttendanceRecord> {
  const lesson = await repositories.lessonSessions.findById(lessonSessionId)
  if (!lesson)
    throw new Error(`Unknown lesson ${lessonSessionId}`)
  const sheet = await submittedSheet(repositories, new AttendanceSheet({
    id: attendanceSheetId({ kind: AttendanceSheetKind.Lesson, lessonSessionId }),
    schoolId: lesson.schoolId,
    classGroupId: lesson.classGroupId,
    kind: AttendanceSheetKind.Lesson,
    lessonSessionId,
    date: lesson.startsAt,
  }))
  const record = new AttendanceRecord({ ...fields, schoolId: sheet.schoolId, sheetId: sheet.id })
  await repositories.attendance.save(record)
  return record
}

/** Saves a mark on a class daily call, creating the call when needed. */
export async function dailyMark(repositories: MarkRepositories, occurrence: { schoolId: string, classGroupId: string, date: Date }, fields: MarkFields): Promise<AttendanceRecord> {
  const sheet = await submittedSheet(repositories, new AttendanceSheet({
    id: attendanceSheetId({ kind: AttendanceSheetKind.Daily, classGroupId: occurrence.classGroupId, date: occurrence.date }),
    schoolId: occurrence.schoolId,
    classGroupId: occurrence.classGroupId,
    kind: AttendanceSheetKind.Daily,
    date: occurrence.date,
  }))
  const record = new AttendanceRecord({ ...fields, schoolId: sheet.schoolId, sheetId: sheet.id })
  await repositories.attendance.save(record)
  return record
}
