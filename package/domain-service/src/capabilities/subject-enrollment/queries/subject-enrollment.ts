import type { AccessPolicies } from '@edaya/authorization'
import type { StudentClassEnrollment, StudentSubjectEnrollment } from '@edaya/core'
import type { BaseSchoolService } from '../../../services/base-school-service'
import type { TimetableEvent } from '../../timetable/queries/timetable'
import { denyResourceAccess } from '@edaya/authorization'
import { assessmentDate } from '../../academics/marks-state'
import { lessonIdOfSheet, recordsForLessons } from '../../attendance/sheets'
import { groupByKey, loadInBatches } from '../../shared/bounded-reads'
import { repositoriesOf } from '../../shared/repositories'
import { buildClassGroupTimetable } from '../../timetable/queries/timetable'
import { schoolDayStart } from '../dates'
import { placementEffectiveAt, subjectRoster } from '../participation'

export async function getStudentSubjectEnrollments(base: BaseSchoolService, input: { studentId: string, academicYearId?: string }) {
  const repositories = repositoriesOf(base, ['academicPeriods', 'subjects'])
  const scoped = await base.access.subjectParticipation.context()
  const placements = await scoped.placements.list({ studentId: input.studentId, ...(input.academicYearId ? { academicYearId: input.academicYearId } : {}) })
  if (!placements.length && !await scoped.students.findById(input.studentId))
    denyResourceAccess()
  const ids = placements.map(row => row.id)
  const offerings = ids.length ? await scoped.classSubjects.list({ classGroupId: { $in: [...new Set(placements.map(row => row.classGroupId))] } }) : []
  const subjects = await repositories.subjects.findByIds([...new Set(offerings.map(row => row.subjectId))])
  const bySubject = new Map(subjects.map(row => [row.id, row]))
  const enrollments = ids.length ? await scoped.subjectEnrollments.list({ studentClassEnrollmentId: { $in: ids } }) : []
  return {
    studentId: input.studentId,
    enrollments: enrollments.filter(row => !row.deletedAt).map(row => row.data),
    periods: (await repositories.academicPeriods.list({ academicYearId: { $in: [...new Set(placements.map(row => row.academicYearId))] } })).map(row => row.data),
    offerings: offerings.map(row => ({ ...row.data, name: bySubject.get(row.subjectId)?.name ?? row.subjectId, isOptional: bySubject.get(row.subjectId)?.isOptional ?? false })),
    placements: placements.map(row => row.data),
  }
}

export async function getClassSubjectRoster(base: BaseSchoolService, input: { classSubjectId: string, at: Date }) {
  const repositories = repositoriesOf(base, ['academicPeriods', 'classGroups', 'enrollments', 'schools', 'students'])
  const scoped = await base.access.subjectParticipation.context()
  const offering = await scoped.classSubjects.findById(input.classSubjectId)
  if (!offering)
    denyResourceAccess()
  const group = await repositories.classGroups.findById(offering.classGroupId)
  const school = group ? await repositories.schools.findById(group.schoolId) : undefined
  const periods = group ? (await repositories.academicPeriods.list({ academicYearId: group.academicYearId })).map(row => row.data) : []
  const zone = school?.timeZone ?? 'UTC'
  const today = new Intl.DateTimeFormat('en-CA', { timeZone: zone, year: 'numeric', month: '2-digit', day: '2-digit' }).format(new Date())
  if (input.at < schoolDayStart(new Date(today), zone))
    return { classSubjectId: offering.id, at: input.at, revision: offering.participationRevision, count: null, basis: 'unavailable' as const, periods, students: [], enrollments: [] }
  // The enrollment scope controls both roster identities and counts, independently of curriculum read access.
  const rows = await scoped.subjectEnrollments.list({ classSubjectId: offering.id })
  const placements = await repositories.enrollments.findByIds([...new Set(rows.map(row => row.studentClassEnrollmentId))])
  const studentIds = subjectRoster({ placements: new Map(placements.map(row => [row.id, row])), enrollments: rows }, offering.id, input.at)
  const students = await repositories.students.findByIds(studentIds)
  return { classSubjectId: offering.id, at: input.at, revision: offering.participationRevision, count: students.length, basis: 'current_selection' as const, periods, students: students.map(row => ({ id: row.id, firstName: row.firstName, lastName: row.lastName })), enrollments: rows.filter(row => row.effectiveAt(input.at)).map(row => row.data) }
}

export async function getStudentTimetable(base: BaseSchoolService, input: { studentId: string, startDate: Date, endDate: Date }, includeUnrecordedHistory = false, authorizedEvents?: Awaited<ReturnType<AccessPolicies['timetable']['studentEventRepositories']>>) {
  const repositories = repositoriesOf(base, ['schools', 'students'])
  const eventRepositories = authorizedEvents ?? await base.access.timetable.studentEventRepositories(input.studentId)
  const student = await repositories.students.findById(input.studentId)
  if (!student)
    denyResourceAccess()
  const school = await repositories.schools.findById(student.schoolId)
  const rangeStart = schoolDayStart(input.startDate, school?.timeZone ?? 'UTC')
  const rangeEnd = schoolDayStart(input.endDate, school?.timeZone ?? 'UTC', 1)
  const placements = eventRepositories.placements
  const groups = [...new Set(placements.filter(row => row.enrolledAt < rangeEnd && (!row.endedAt || row.endedAt > rangeStart)).map(row => row.classGroupId))]
  const timetables = await Promise.all(groups.map(classGroupId => buildClassGroupTimetable(eventRepositories, { startDate: rangeStart, endDate: new Date(rangeEnd.getTime() - 1), classGroupId })))
  const candidates = timetables.flatMap(t => t.events).filter(event => event.startsAt >= rangeStart && event.startsAt < rangeEnd)
  const events = await filterStudentTimetableEvents(base, student.id, placements, candidates, includeUnrecordedHistory)
  events.sort((a, b) => a.startsAt.getTime() - b.startsAt.getTime())
  return { studentId: student.id, startDate: input.startDate.toISOString().slice(0, 10), endDate: input.endDate.toISOString().slice(0, 10), events }
}

export async function filterStudentTimetableEvents(
  base: BaseSchoolService,
  studentId: string,
  placements: StudentClassEnrollment[],
  candidates: TimetableEvent[],
  includeUnrecordedHistory: boolean,
  now = new Date(),
) {
  const repositories = repositoriesOf(base, ['assessmentResults', 'assessments', 'attendance', 'lessonSessions', 'subjectEnrollments', 'teacherCorrections'])
  const past = candidates.filter(event => event.startsAt < now && event.classSubjectId)
  const pastLessonIds = past.filter(event => event.kind === 'lesson').map(event => event.id)
  const placementById = new Map(placements.map(row => [row.id, row]))
  const needsParticipation = candidates.some(event => event.classSubjectId && (includeUnrecordedHistory || event.startsAt >= now))
  const only = candidates.length === 1 ? candidates[0] : undefined
  const selectionRead = loadInBatches(needsParticipation ? [...placementById.keys()] : [], ids => repositories.subjectEnrollments.list({
    studentClassEnrollmentId: { $in: ids },
    ...(only?.classSubjectId ? { classSubjectId: only.classSubjectId } : {}),
  }))
  function effective(row: StudentSubjectEnrollment, at: Date) {
    const placement = placementById.get(row.studentClassEnrollmentId)
    return placement !== undefined && placementEffectiveAt(placement, at) && row.effectiveAt(at)
  }
  // A lesson already proved by selection needs no separate saved-register or marks evidence.
  if (only?.kind === 'lesson' && includeUnrecordedHistory && only.classSubjectId && (await selectionRead).some(row => effective(row, only.startsAt)))
    return candidates
  const [assessments, linkedAssessments, enrollments, lessonRecords, callStates] = await Promise.all([
    loadInBatches(candidates.filter(event => event.kind === 'assessment').map(event => event.id), ids => repositories.assessments.findByIds(ids)),
    loadInBatches(pastLessonIds, ids => repositories.assessments.list({ lessonSessionId: { $in: ids } })),
    selectionRead,
    recordsForLessons(repositories, pastLessonIds, { studentId }),
    loadInBatches(pastLessonIds, ids => repositories.teacherCorrections.attendanceLessonStates(base.actor.schoolId, ids, studentId)),
  ])
  const pastAssessmentIds = new Set(past.filter(event => event.kind === 'assessment').map(event => event.id))
  const evidenceAssessments = [...assessments.filter(row => pastAssessmentIds.has(row.id)), ...linkedAssessments]
  const evidenceIds = evidenceAssessments.map(row => row.id)
  const [sessions, marks] = await Promise.all([
    loadInBatches(assessments.flatMap(row => row.lessonSessionId ? [row.lessonSessionId] : []), ids => repositories.lessonSessions.findByIds(ids)),
    loadInBatches(evidenceIds, ids => repositories.assessmentResults.list({ studentId, assessmentId: { $in: ids } })),
  ])
  const sessionsById = new Map(sessions.map(row => [row.id, row]))
  const assessmentDates = new Map(await Promise.all(assessments.map(async row => [row.id, await assessmentDate(row, { lessonSessions: { findById: async id => sessionsById.get(id) } })] as const)))
  const savedLessons = new Set([...lessonRecords.flatMap(row => lessonIdOfSheet(row.sheetId) ?? []), ...callStates.filter(row => row.includesStudent).map(row => row.lessonId)])
  const savedAssessments = new Set([...marks.map(row => row.assessmentId), ...evidenceAssessments.filter(row => row.marksStatus !== 'draft' && row.marksReview.rosterStudentIds.includes(studentId)).map(row => row.id)])
  for (const assessment of linkedAssessments) {
    if (assessment.lessonSessionId && savedAssessments.has(assessment.id))
      savedLessons.add(assessment.lessonSessionId)
  }
  const byOffering = groupByKey(enrollments, row => row.classSubjectId)
  function participates(offeringId: string, at: Date): boolean {
    return (byOffering.get(offeringId) ?? []).some(row => effective(row, at))
  }
  return candidates.filter((event) => {
    if (!event.classSubjectId)
      return placements.some(row => row.classGroupId === event.classGroupId && placementEffectiveAt(row, event.startsAt))
    if (event.startsAt < now) {
      const saved = event.kind === 'assessment' ? savedAssessments.has(event.id) : savedLessons.has(event.id)
      return saved || (includeUnrecordedHistory && participates(event.classSubjectId, assessmentDates.get(event.id) ?? event.startsAt))
    }
    return participates(event.classSubjectId, assessmentDates.get(event.id) ?? event.startsAt)
  })
}
