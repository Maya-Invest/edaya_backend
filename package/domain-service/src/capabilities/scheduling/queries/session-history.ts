import type { AttendanceRecord } from '@edaya/core'
import type { BaseSchoolService } from '../../../services/base-school-service'
import { denyResourceAccess } from '@edaya/authorization'
import { AttendanceSheetKind, BusinessRuleViolationError } from '@edaya/core'
import { lessonIdOfSheet, lessonSheetId, recordsForLessons } from '../../attendance/sheets'
import { loadInBatches } from '../../shared/bounded-reads'
import { repositoriesOf } from '../../shared/repositories'
import { getStudentTimetable } from '../../subject-enrollment/queries/subject-enrollment'
import { buildTeacherTimetable } from '../../timetable/queries/timetable'

export interface SessionHistoryInput {
  academicYearId: string
  startDate: Date
  endDate: Date
}

async function historyContext(base: BaseSchoolService, input: SessionHistoryInput, access = base.access) {
  const repositories = repositoriesOf(base, ['academicYears', 'schools'])
  const scope = await access.entity('academicYears').readScope()
  const year = await repositories.academicYears.forAccess(scope).findById(input.academicYearId)
  if (!year)
    denyResourceAccess()
  const day = (d: Date) => d.toISOString().slice(0, 10)
  if (input.endDate < input.startDate || input.endDate.getTime() - input.startDate.getTime() > 30 * 86400000)
    throw new BusinessRuleViolationError('INVALID_HISTORY_RANGE', 'History windows must be at most 31 days')
  const school = await repositories.schools.findById(base.actor.schoolId)
  const timeZone = school?.timeZone ?? 'UTC'
  const now = new Date()
  const formatter = new Intl.DateTimeFormat('en-CA', { timeZone, year: 'numeric', month: '2-digit', day: '2-digit' })
  const localDay = (date: Date) => formatter.format(date)
  const startDate = [day(input.startDate), day(year.startDate)].sort().at(-1)!
  const endDate = [day(input.endDate), day(year.endDate), localDay(now)].sort()[0]!
  return { startDate, endDate, timeZone, now, localDay, hasMore: startDate > day(year.startDate) }
}

function attendanceSummary(record: AttendanceRecord | undefined) {
  return record ? { status: record.status, justificationStatus: record.justificationStatus, reason: record.reason ?? null } : null
}

function logbookHasContent(raw: string | undefined) {
  if (!raw?.trim())
    return false
  if (!raw.trim().startsWith('{"edayaLogbook":'))
    return true
  try {
    const note = JSON.parse(raw).edayaLogbook
    return ['content', 'homework', 'familySummary'].some(key => typeof note[key] === 'string' && note[key].trim()) || (Array.isArray(note.objectives) && note.objectives.some((v: unknown) => typeof v === 'string' && v.trim()))
  }
  catch { return true }
}

export function getStudentSessionHistory(base: BaseSchoolService, input: SessionHistoryInput & { studentId: string }) {
  return base.atomicExecution.execute(() => readStudentHistory(base, input), { readSnapshot: true })
}

async function readStudentHistory(base: BaseSchoolService, input: SessionHistoryInput & { studentId: string }) {
  const repositories = repositoriesOf(base, ['attendance', 'attendanceSheets', 'classGroups', 'enrollments'])
  const access = base.access.forOperation()
  // Authenticate the exact child even when the requested date window is empty.
  const eventRepositories = await access.timetable.studentEventRepositories(input.studentId)
  const context = await historyContext(base, input, access)
  const { startDate, endDate, timeZone, hasMore, now } = context
  if (endDate < startDate)
    return { startDate, endDate, timeZone, hasMore: false, entries: [] }
  const timetable = await getStudentTimetable(base, { studentId: input.studentId, startDate: new Date(startDate), endDate: new Date(endDate) }, true, eventRepositories)
  const attendanceScope = await access.entity('attendance').readScope()
  const scopedAttendance = repositories.attendance.forAccess(attendanceScope)
  const groups = await repositories.classGroups.findByIds([...new Set(timetable.events.map(e => e.classGroupId))])
  const yearGroups = new Set(groups.filter(g => g.academicYearId === input.academicYearId).map(g => g.id))
  const events = timetable.events.filter(event => yearGroups.has(event.classGroupId) && event.status !== 'cancelled' && event.endsAt <= now)

  // Lesson marks hang off the lesson's sheet; daily marks off the class daily sheets in range.
  const lessonIds = events.filter(event => event.kind === 'lesson').map(event => event.id)
  const placements = await repositories.enrollments.list({ studentId: input.studentId, academicYearId: input.academicYearId })
  const dailySheets = placements.length
    ? await repositories.attendanceSheets.list({ kind: AttendanceSheetKind.Daily, classGroupId: { $in: [...new Set(placements.map(row => row.classGroupId))] }, date: { $gte: new Date(startDate), $lte: new Date(endDate) } })
    : []
  const sheetDates = new Map(dailySheets.map(sheet => [sheet.id, sheet.date]))
  const sheetIds = [...lessonIds.map(lessonSheetId), ...dailySheets.map(sheet => sheet.id)]
  const rows = await loadInBatches(sheetIds, batch => scopedAttendance.list({ studentId: input.studentId, sheetId: { $in: batch } }))
  const byLesson = new Map<string, AttendanceRecord>()
  const dailyRecords: AttendanceRecord[] = []
  for (const row of rows) {
    const lessonId = lessonIdOfSheet(row.sheetId)
    if (lessonId)
      byLesson.set(lessonId, row)
    else
      dailyRecords.push(row)
  }
  const entries = events.map(event => ({
    ...event,
    attendance: attendanceSummary(event.kind === 'lesson' ? byLesson.get(event.id) : undefined),
    attendanceComplete: null,
    logbookComplete: null,
  }))
  const daily = dailyRecords.map(r => ({
    id: r.id,
    kind: 'daily' as const,
    title: '',
    startsAt: sheetDates.get(r.sheetId)!,
    endsAt: sheetDates.get(r.sheetId)!,
    attendance: attendanceSummary(r),
    attendanceComplete: null,
    logbookComplete: null,
  }))
  return { startDate, endDate, timeZone, hasMore, entries: [...entries, ...daily].sort((a, b) => b.startsAt.getTime() - a.startsAt.getTime() || a.id.localeCompare(b.id)) }
}

export async function getTeacherSessionHistory(base: BaseSchoolService, input: SessionHistoryInput & { teacherId: string, classGroupId?: string, classSubjectId?: string }) {
  const baseRepositories = repositoriesOf(base, ['attendance', 'classSubjectProgress', 'teacherCorrections'])
  const repositories = await base.access.timetable.teacherEventRepositories(input.teacherId)
  const context = await historyContext(base, input)
  const { startDate, endDate, timeZone, hasMore, now } = context
  if (endDate < startDate)
    return { startDate, endDate, timeZone, hasMore: false, entries: [] }
  // Query a padded UTC range, then filter by school calendar days.
  const timetable = await buildTeacherTimetable(repositories, { teacherId: input.teacherId, startDate: new Date(new Date(startDate).getTime() - 86400000), endDate: new Date(new Date(endDate).getTime() + 86400000) })
  const groups = await repositories.classGroups.findByIds([...new Set(timetable.events.map(e => e.classGroupId))])
  const yearGroups = new Set(groups.filter(g => g.academicYearId === input.academicYearId).map(g => g.id))
  const events = timetable.events.filter(e => yearGroups.has(e.classGroupId) && e.status !== 'cancelled' && e.endsAt <= now && context.localDay(e.startsAt) >= startDate && context.localDay(e.startsAt) <= endDate && (!input.classGroupId || e.classGroupId === input.classGroupId) && (!input.classSubjectId || e.classSubjectId === input.classSubjectId))
  const ids = events.filter(e => e.kind === 'lesson').map(e => e.id)
  const [lessons, records, progress, states] = await Promise.all([
    loadInBatches(ids, chunk => repositories.lessonSessions.findByIds(chunk)),
    recordsForLessons(baseRepositories, ids),
    loadInBatches(ids, chunk => baseRepositories.classSubjectProgress.list({ lessonSessionId: { $in: chunk } })),
    loadInBatches(ids, chunk => baseRepositories.teacherCorrections.attendanceLessonStates(base.actor.schoolId, chunk)),
  ])
  const locks = new Map(states.map(row => [row.lessonId, row.locked]))
  const recorded = new Set(records.flatMap(row => lessonIdOfSheet(row.sheetId) ?? []))
  const completed = new Set(progress.filter(row => row.completed !== null).map(row => row.lessonSessionId))
  for (const lesson of lessons) {
    if (logbookHasContent(lesson.sessionNote))
      completed.add(lesson.id)
  }
  const entries = events.map(event => ({
    ...event,
    attendance: null,
    attendanceComplete: event.kind === 'lesson' ? locks.get(event.id) ?? recorded.has(event.id) : null,
    logbookComplete: event.kind === 'lesson' ? completed.has(event.id) : null,
  }))
  return { startDate, endDate, timeZone, hasMore, entries: entries.sort((a, b) => b.startsAt.getTime() - a.startsAt.getTime() || a.id.localeCompare(b.id)) }
}
