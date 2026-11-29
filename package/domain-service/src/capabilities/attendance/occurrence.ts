import type { AttendanceOccurrence, AttendanceSheet } from '@edaya/core'
import type { SchoolRepositories } from '../../ports/school-repositories'
import { denyResourceAccess } from '@edaya/authorization'
import { AttendanceSheet as AttendanceSheetEntity, attendanceSheetId, AttendanceSheetKind, normalizeDate } from '@edaya/core'
import { schoolBound } from '../shared/school-bound'

const DAY_MS = 86_400_000

/** Everything an attendance call needs to know about what it is attached to. */
export interface AttendanceOccurrenceContext {
  sheetId: string
  kind: AttendanceSheetKind
  schoolId: string
  classGroupId: string
  classSubjectId?: string
  lessonSessionId?: string
  /** Calendar day of the call. */
  date: Date
  /** Window in which the call is live: the lesson, or the whole calendar day. */
  startsAt: Date
  endsAt: Date
}

type OccurrenceRepositories = Pick<SchoolRepositories, 'lessonSessions' | 'classGroups'>

/** Resolves a lesson or a class daily entry within the caller's school. */
export async function resolveAttendanceOccurrence(repositories: OccurrenceRepositories, schoolId: string, occurrence: AttendanceOccurrence): Promise<AttendanceOccurrenceContext> {
  if (occurrence.kind === AttendanceSheetKind.Lesson) {
    const lesson = await schoolBound(repositories.lessonSessions, schoolId).findById(occurrence.lessonSessionId)
    if (!lesson)
      denyResourceAccess()
    return {
      sheetId: attendanceSheetId(occurrence),
      kind: AttendanceSheetKind.Lesson,
      schoolId,
      classGroupId: lesson.classGroupId,
      classSubjectId: lesson.classSubjectId,
      lessonSessionId: lesson.id,
      date: normalizeDate(lesson.startsAt),
      startsAt: lesson.startsAt,
      endsAt: lesson.endsAt,
    }
  }
  const classGroup = await schoolBound(repositories.classGroups, schoolId).findById(occurrence.classGroupId)
  if (!classGroup)
    denyResourceAccess()
  const date = normalizeDate(occurrence.date)
  return {
    sheetId: attendanceSheetId(occurrence),
    kind: AttendanceSheetKind.Daily,
    schoolId,
    classGroupId: classGroup.id,
    date,
    startsAt: date,
    endsAt: new Date(date.getTime() + DAY_MS),
  }
}

/** The occurrence context of an existing sheet. */
export async function occurrenceOfSheet(repositories: OccurrenceRepositories, sheet: AttendanceSheet): Promise<AttendanceOccurrenceContext> {
  return resolveAttendanceOccurrence(repositories, sheet.schoolId, sheet.occurrence)
}

/** A new, empty draft call for an occurrence. */
export function startSheet(context: AttendanceOccurrenceContext): AttendanceSheet {
  return new AttendanceSheetEntity({
    id: context.sheetId,
    schoolId: context.schoolId,
    classGroupId: context.classGroupId,
    kind: context.kind,
    lessonSessionId: context.lessonSessionId,
    date: context.date,
  })
}
