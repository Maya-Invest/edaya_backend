import type { AttendanceRecord, AttendanceSheet, LessonSession } from '@edaya/core'
import type { SchoolRepositories } from '../../ports/school-repositories'
import { AttendanceSheet as AttendanceSheetEntity, attendanceSheetId, AttendanceSheetKind } from '@edaya/core'
import { loadInBatches } from '../shared/bounded-reads'

/** Sheet id of a lesson's attendance call. */
export function lessonSheetId(lessonSessionId: string): string {
  return attendanceSheetId({ kind: AttendanceSheetKind.Lesson, lessonSessionId })
}

/**
 * Sheet id for inputs that still name an occurrence the pre-sheet way: a lesson ID, or a daily
 * entry ID in either legacy form (`<class>:<date>` or `daily:<class>:<date>`). Assessment
 * occurrences have no attendance call, so they resolve to nothing.
 */
export function legacyAnchorSheetId(anchor: { attendanceId?: string, lessonSessionId?: string, assessmentId?: string }): string | undefined {
  if (anchor.lessonSessionId)
    return lessonSheetId(anchor.lessonSessionId)
  if (anchor.attendanceId)
    return anchor.attendanceId.startsWith('daily:') ? anchor.attendanceId : `daily:${anchor.attendanceId}`
  return undefined
}

/** Sheets for a set of records, keyed by sheet id. */
export async function sheetsForRecords(repositories: Pick<SchoolRepositories, 'attendanceSheets'>, records: readonly AttendanceRecord[]): Promise<Map<string, AttendanceSheet>> {
  const ids = [...new Set(records.map(record => record.sheetId))]
  const sheets = await loadInBatches(ids, batch => repositories.attendanceSheets.list({ id: { $in: batch } }))
  return new Map(sheets.map(sheet => [sheet.id, sheet]))
}

/** Attendance marks taken in the given lessons. */
export async function recordsForLessons(repositories: Pick<SchoolRepositories, 'attendance'>, lessonSessionIds: readonly string[], filter: { studentId?: string } = {}): Promise<AttendanceRecord[]> {
  const sheetIds = [...new Set(lessonSessionIds)].map(lessonSheetId)
  return loadInBatches(sheetIds, batch => repositories.attendance.list({ ...filter, sheetId: { $in: batch } }))
}

/** Lesson session id of a lesson sheet id, or undefined for a daily sheet. */
export function lessonIdOfSheet(sheetId: string): string | undefined {
  return sheetId.startsWith('lesson:') ? sheetId.slice('lesson:'.length) : undefined
}

/**
 * Bumps a lesson call's version so open editors reload after its roster or timing changed.
 * Creates an empty draft at version 1 when no call exists yet, matching the old call-state behaviour.
 */
export async function invalidateLessonSheet(repositories: Pick<SchoolRepositories, 'attendanceSheets'>, lesson: LessonSession): Promise<AttendanceSheet> {
  const id = lessonSheetId(lesson.id)
  const sheet = await repositories.attendanceSheets.findById(id)
  const next = sheet
    ? sheet.copyWith({ version: sheet.version + 1, classGroupId: lesson.classGroupId, date: lesson.startsAt })
    : new AttendanceSheetEntity({ id, schoolId: lesson.schoolId, classGroupId: lesson.classGroupId, kind: AttendanceSheetKind.Lesson, lessonSessionId: lesson.id, date: lesson.startsAt, version: 1 })
  await repositories.attendanceSheets.save(next)
  return next
}

/** Whether a student appears on a call: in its draft, or on the roster of a submitted call. */
export function sheetIncludesStudent(sheet: AttendanceSheet, studentId: string): boolean {
  return sheet.draftEntries.some(entry => entry.studentId === studentId) || (sheet.submitted && sheet.rosterStudentIds.includes(studentId))
}
