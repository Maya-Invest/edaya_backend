import type { AccessPolicies } from '@edaya/authorization'
import type { Assessment } from '@edaya/core'
import type { BaseSchoolService } from '../../../services/base-school-service'
import type { TimetableEvent, TimetableEventKind } from '../../timetable/queries/timetable'
import { AuthorizationError, denyResourceAccess } from '@edaya/authorization'
import { guardianLogbookText } from '../../academics/guardian-logbook-text'
import { getGuardianAssessmentResult } from '../../academics/queries/guardian-period-results'
import { lessonSheetId } from '../../attendance/sheets'
import { loadInBatches } from '../../shared/bounded-reads'
import { repositoriesOf } from '../../shared/repositories'
import { schoolDayStart } from '../../subject-enrollment/dates'
import { filterStudentTimetableEvents } from '../../subject-enrollment/queries/subject-enrollment'
import { isInClassTimetableAssessment, lessonEventFromSession, selectedAssessmentEvent } from '../../timetable/queries/timetable'

interface GuardianOccurrenceInput { studentId: string, academicYearId: string, occurrenceId: string, kind?: TimetableEventKind }
interface SelectedOccurrence { event: TimetableEvent, sessionNote?: string, assessment?: Assessment }

async function findOccurrence(repos: Awaited<ReturnType<AccessPolicies['timetable']['studentEventRepositories']>>, input: GuardianOccurrenceInput): Promise<SelectedOccurrence | undefined> {
  const kinds = new Set<TimetableEventKind>([...(input.kind ? [input.kind] : []), 'lesson', 'assessment'])
  for (const kind of kinds) {
    if (kind === 'lesson') {
      const row = await repos.lessonSessions.findById(input.occurrenceId)
      if (row)
        return { event: lessonEventFromSession(row), sessionNote: row.sessionNote }
    }
    else {
      const row = await repos.assessments.findById(input.occurrenceId)
      if (row && isInClassTimetableAssessment(row)) {
        const lesson = row.lessonSessionId && !(row.startsAt && row.endsAt) ? await repos.lessonSessions.findById(row.lessonSessionId) : undefined
        const event = selectedAssessmentEvent(row, lesson)
        if (event)
          return { event, assessment: row }
      }
    }
  }
  return undefined
}

async function lessonLogbook(base: BaseSchoolService, access: AccessPolicies, selected: SelectedOccurrence) {
  const repositories = repositoriesOf(base, ['classSubjectMatters', 'classSubjectProgress', 'subjectMatters'])
  const { event, sessionNote } = selected
  if (event.kind !== 'lesson' || !event.classSubjectId)
    return null
  const progress = await repositories.classSubjectProgress.forAccess(await access.entity('classSubjectProgress').readScope()).list({ lessonSessionId: event.id })
  const content = guardianLogbookText(sessionNote) ?? ''
  if (!progress.length)
    return content ? { content, chapters: [] } : null
  const scopedLinks = repositories.classSubjectMatters.forAccess(await access.entity('classSubjectMatters').readScope())
  const links = await loadInBatches(progress.map(row => row.classSubjectMatterId), ids => scopedLinks.list({ id: { $in: ids }, classSubjectId: event.classSubjectId }))
  const scopedDefinitions = repositories.subjectMatters.forAccess(await access.entity('subjectMatters').readScope())
  const definitions = await loadInBatches(links.map(row => row.subjectMatterId), ids => scopedDefinitions.findByIds(ids))
  const names = new Map(definitions.map(row => [row.id, row.name]))
  const chapterNames = new Map(links.map(row => [row.id, names.get(row.subjectMatterId)]))
  return { content, chapters: progress.map(row => ({ name: chapterNames.get(row.classSubjectMatterId) ?? null, completed: row.completed, notes: row.notes ?? null })) }
}

async function assessmentDetails(base: BaseSchoolService, access: AccessPolicies, studentId: string, row?: Assessment) {
  if (!row)
    return null
  let mark: Awaited<ReturnType<typeof getGuardianAssessmentResult>>['mark'] = null
  if (row.marksStatus === 'submitted') {
    try {
      const result = await getGuardianAssessmentResult(base, { studentId, assessmentId: row.id }, access)
      mark = result.mark
    }
    catch (error) {
      if (!(error instanceof AuthorizationError))
        throw error
    }
  }
  return { description: row.description ?? null, maxScore: row.maxScore, coefficient: row.coefficient, mark }
}

export async function getGuardianOccurrenceDetail(base: BaseSchoolService, input: GuardianOccurrenceInput) {
  const repositories = repositoriesOf(base, ['academicYears', 'attendance', 'schools'])
  if (base.actor.kind !== 'guardian')
    denyResourceAccess()
  return base.atomicExecution.execute(async () => {
    const access = base.access.forOperation()
    const repos = await access.timetable.studentEventRepositories(input.studentId)
    const year = await repositories.academicYears.forAccess(await access.entity('academicYears').readScope()).findById(input.academicYearId)
    if (!year)
      denyResourceAccess()
    const yearPlacements = repos.placements.filter(row => row.academicYearId === year.id)
    if (!yearPlacements.length)
      return { occurrence: null }
    const selected = await findOccurrence(repos, input)
    if (!selected)
      return { occurrence: null }
    const { event } = selected
    const placements = yearPlacements.filter(row => row.classGroupId === event.classGroupId)
    if (!placements.length)
      return { occurrence: null }
    const now = new Date()
    const history = event.endsAt <= now
    const timeZone = (await repositories.schools.findById(base.actor.schoolId))?.timeZone ?? 'UTC'
    if (event.startsAt < schoolDayStart(year.startDate, timeZone) || event.startsAt >= schoolDayStart(year.endDate, timeZone, 1) || (history && event.status === 'cancelled'))
      return { occurrence: null }
    // Historical evidence can outlive elective selection, within the relevant placement window.
    const windowStart = schoolDayStart(event.startsAt, timeZone, -1)
    const windowEnd = schoolDayStart(event.startsAt, timeZone, 2)
    if (!placements.some(row => row.enrolledAt < windowEnd && (!row.endedAt || row.endedAt > windowStart)))
      return { occurrence: null }
    const visible = await filterStudentTimetableEvents(base, input.studentId, placements, [event], history, now)
    if (!visible.length)
      return { occurrence: null }
    const field = { lesson: 'lessonSessionId', assessment: 'assessmentId' }[event.kind]
    const scopedAttendance = repositories.attendance.forAccess(await access.entity('attendance').readScope())
    // Only lessons have an attendance call; assessments carry marks, not attendance.
    const [[record], logbook, assessment] = await Promise.all([
      event.kind === 'lesson' ? scopedAttendance.list({ studentId: input.studentId, sheetId: lessonSheetId(event.id), $limit: 1 }) : Promise.resolve([]),
      lessonLogbook(base, access, selected),
      assessmentDetails(base, access, input.studentId, selected.assessment),
    ])
    return { occurrence: {
      id: event.id,
      kind: event.kind,
      title: event.title,
      startsAt: event.startsAt.toISOString(),
      endsAt: event.endsAt.toISOString(),
      classSubjectId: event.classSubjectId ?? null,
      subjectLabel: event.kind === 'lesson' ? event.title : null,
      status: event.status ?? null,
      attendance: record ? { id: record.id, date: event.startsAt.toISOString().slice(0, 10), status: record.status, justificationStatus: record.justificationStatus, reason: record.reason ?? null, [field]: event.id } : null,
      logbook,
      assessment,
    } }
  }, { readSnapshot: true })
}
