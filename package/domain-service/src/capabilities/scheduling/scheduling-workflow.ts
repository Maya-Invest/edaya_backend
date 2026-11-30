import type { CalendarEventInput, ClassGroup, ScheduleInput, UpdateLessonSessionInput } from '@edaya/core'
import type { BaseSchoolService } from '../../services/base-school-service'
import type { SchedulingWorkflowRepositories } from '../../services/runtime/workflow-repository-catalog'
import { BusinessRuleViolationError, CalendarEvent, calendarEventBlocksTimetable, CalendarEventScopeKind, civilDateKey, LessonSession, normalizeDate, OccurrenceStatus, Schedule, ScheduleKind, TeacherAssignmentKind, TeacherAssignmentStatus, updateLessonSessionSchema } from '@edaya/core'
import { pickWorkflowRepositories } from '../../services/runtime/workflow-repository-catalog'
import { academicStateLock } from '../academics/marks-state'
import { BaseServiceWorkflow } from '../shared/base-service-workflow'
import { applyEdits } from '../shared/edits'

import { denyResourceAccess } from './access'
import { materializeOccurrences } from './materialize-occurrences'
import { assertNoSessionConflict } from './schedule-conflicts'

function nextUtcCalendarDate(date: Date): Date {
  const nextDate = new Date(date)
  nextDate.setUTCDate(nextDate.getUTCDate() + 1)
  return normalizeDate(nextDate)
}

export interface SaveScheduleInput {
  schedule: ScheduleInput
  materialize?: boolean
}

export interface MaterializeScheduleInput {
  scheduleId: string
}

export type CreateScheduleInput = ScheduleInput
export type CreateCalendarEventInput = CalendarEventInput

export interface CancelLessonSessionInput {
  lessonSessionId: string
}

export interface RescheduleOccurrenceInput {
  lessonSessionId?: string
  startsAt: Date
  endsAt: Date
}

export class SchedulingServiceWorkflow extends BaseServiceWorkflow {
  private withAcademicState<T>(operation: () => Promise<T>): Promise<T> {
    return this.baseService.atomicExecution.execute(operation, { lockKeys: [academicStateLock(this.baseService.actor.schoolId)] })
  }

  private readonly repositories: SchedulingWorkflowRepositories

  constructor(base: BaseSchoolService) {
    super(base)
    this.repositories = pickWorkflowRepositories('scheduling', base.repositories)
  }

  async saveSchedule({ schedule: input, materialize = true }: SaveScheduleInput): Promise<Schedule> {
    return this.withAcademicState(async () => {
      const schedule = await this.createSchedule(input)
      if (materialize) {
        await this.materializeSchedule({ scheduleId: schedule.id })
      }
      return schedule
    })
  }

  async createSchedule(input: CreateScheduleInput): Promise<Schedule> {
    return this.withAcademicState(async () => {
      const classGroup = await this.requireClassGroup(input.classGroupId)
      const schedule = new Schedule({
        ...input,
        schoolId: input.schoolId ?? classGroup.schoolId,
      })
      await this.baseService.entities.schedules.save(schedule)
      return schedule
    })
  }

  async createCalendarEvent(input: CreateCalendarEventInput): Promise<CalendarEvent> {
    return this.withAcademicState(async () => {
      const event = new CalendarEvent(input)
      await this.baseService.entities.calendarEvents.save(event)
      return event
    })
  }

  async materializeSchedule({ scheduleId }: MaterializeScheduleInput): Promise<LessonSession[]> {
    return this.withAcademicState(async () => {
      const schedule = await this.requireSchedule(scheduleId)
      if (schedule.scheduleKind === ScheduleKind.Lesson) {
        return this.materializeLessonSchedule(schedule)
      }
      throw new BusinessRuleViolationError('INVALID_SCHEDULE_KIND', `Schedule ${scheduleId} has unsupported kind ${schedule.scheduleKind}`)
    })
  }

  private async materializeLessonSchedule(schedule: Schedule): Promise<LessonSession[]> {
    const offering = schedule.classSubjectId ? await this.repositories.classSubjects.findById(schedule.classSubjectId) : undefined
    if (!offering?.isOffered)
      return []
    const classGroup = await this.requireClassGroup(schedule.classGroupId)
    await this.authorizeTimetableCreate(classGroup)
    const academicYear = await this.requireAcademicYear(classGroup.academicYearId, classGroup.schoolId)
    const school = await this.requireSchool(classGroup.schoolId)
    const displayLabel = await this.resolveLessonDisplayLabel(schedule)
    const nonSchoolDates = await this.buildNonSchoolDates(classGroup)
    // Each lesson names the teachers assigned to its subject on that day, as
    // generated lessons do, so it appears on their timetables.
    const assignments = await this.repositories.teacherAssignments.list({
      classSubjectId: schedule.classSubjectId!,
      kind: TeacherAssignmentKind.Subject,
      status: TeacherAssignmentStatus.Active,
    })
    const teachersAt = ({ startsAt, endsAt }: { startsAt: Date, endsAt: Date }) => [...new Set(assignments
      .filter(assignment => (!assignment.startsAt || assignment.startsAt < endsAt) && (!assignment.endsAt || startsAt < assignment.endsAt))
      .map(assignment => assignment.teacherId))]
    return this.withAcademicState(() => materializeOccurrences({
      list: () => this.repositories.lessonSessions.list({ scheduleId: schedule.id }),
      save: entity => this.baseService.entities.lessonSessions.save(entity),
      create: occurrence => new LessonSession({ ...occurrence, schoolId: schedule.schoolId, classGroupId: classGroup.id, scheduleId: schedule.id, classSubjectId: schedule.classSubjectId!, timetableTeacherIds: teachersAt(occurrence), status: OccurrenceStatus.Pending, isException: false }),
      update: (existing, occurrence) => existing.copyWith({ ...occurrence, classSubjectId: schedule.classSubjectId!, timetableTeacherIds: teachersAt(occurrence) }),
      assertNoConflict: occurrence => this.assertNoScheduleConflict({ ...occurrence, classGroupId: classGroup.id, excludeLessonSessionId: occurrence.id }),
    }, { schedule, academicYear, displayLabel, nonSchoolDates, enforceConflicts: school.enforceScheduleConflicts }))
  }

  async cancelLessonSession({ lessonSessionId }: CancelLessonSessionInput): Promise<LessonSession> {
    return this.withAcademicState(async () => {
      const lessonSession = await this.requireLessonSession(lessonSessionId)
      const classGroup = await this.requireClassGroup(lessonSession.classGroupId)
      await this.authorizeTimetableUpdate(classGroup)
      if (lessonSession.status === OccurrenceStatus.Completed) {
        throw new BusinessRuleViolationError(
          'OCCURRENCE_IMMUTABLE',
          `Lesson session ${lessonSession.id} is completed and cannot be cancelled`,
        )
      }
      if (lessonSession.status === OccurrenceStatus.Cancelled) {
        return lessonSession
      }
      const cancelled = lessonSession.copyWith({
        status: OccurrenceStatus.Cancelled,
        isException: true,
      })
      await this.baseService.entities.lessonSessions.save(cancelled)
      return cancelled
    })
  }

  /** Label and taught subject; timing goes through rescheduleOccurrence and notes through the logbook. */
  async updateLessonSession(raw: UpdateLessonSessionInput): Promise<LessonSession> {
    const { lessonSessionId, ...changes } = updateLessonSessionSchema.parse(raw)
    return this.withAcademicState(async () => {
      const lessonSession = await this.requireLessonSession(lessonSessionId)
      await this.authorizeTimetableUpdate(await this.requireClassGroup(lessonSession.classGroupId))
      const updated = new LessonSession(applyEdits(lessonSession.data, changes))
      await this.baseService.entities.lessonSessions.save(updated)
      return updated
    })
  }

  async rescheduleOccurrence({
    lessonSessionId,
    startsAt,
    endsAt,
  }: RescheduleOccurrenceInput): Promise<LessonSession> {
    return this.withAcademicState(async () => {
      if (!lessonSessionId) {
        throw new BusinessRuleViolationError(
          'INVALID_OCCURRENCE_TARGET',
          'rescheduleOccurrence requires lessonSessionId',
        )
      }

      const lessonSession = await this.requireLessonSession(lessonSessionId)
      const classGroup = await this.requireClassGroup(lessonSession.classGroupId)
      await this.authorizeTimetableUpdate(classGroup)
      if (lessonSession.status !== OccurrenceStatus.Pending) {
        throw new BusinessRuleViolationError(
          'OCCURRENCE_IMMUTABLE',
          `Lesson session ${lessonSession.id} cannot be rescheduled while ${lessonSession.status}`,
        )
      }
      const school = await this.requireSchool(classGroup.schoolId)
      if (school.enforceScheduleConflicts) {
        await this.assertNoScheduleConflict({
          classGroupId: classGroup.id,
          startsAt,
          endsAt,
          excludeLessonSessionId: lessonSession.id,
        })
      }
      const rescheduled = lessonSession.copyWith({ startsAt, endsAt, isException: true })
      await this.baseService.entities.lessonSessions.save(rescheduled)
      return rescheduled
    })
  }

  private async requireSchedule(scheduleId: string): Promise<Schedule> {
    const schedule = await this.repositories.schedules.findById(scheduleId)
    if (!schedule) {
      denyResourceAccess()
    }
    const classGroup = await this.repositories.classGroups.findById(schedule.classGroupId)
    if (!classGroup || classGroup.schoolId !== this.baseService.actor.schoolId) {
      denyResourceAccess()
    }
    return schedule
  }

  private async requireAcademicYear(academicYearId: string, schoolId: string) {
    const academicYear = await this.repositories.academicYears.findById(academicYearId)
    if (!academicYear || academicYear.schoolId !== schoolId) {
      denyResourceAccess()
    }
    return academicYear
  }

  private async requireSchool(schoolId: string) {
    const school = await this.repositories.schools.findById(schoolId)
    if (!school) {
      denyResourceAccess()
    }
    return school
  }

  private async resolveLessonDisplayLabel(schedule: Schedule): Promise<string> {
    if (!schedule.classSubjectId) {
      return schedule.title
    }
    const classSubject = await this.repositories.classSubjects.findById(schedule.classSubjectId)
    if (!classSubject) {
      return schedule.title
    }
    const subject = await this.repositories.subjects.findById(classSubject.subjectId)
    return subject?.name ?? schedule.title
  }

  private async buildNonSchoolDates(classGroup: ClassGroup): Promise<Set<string>> {
    const calendarEvents = await this.repositories.calendarEvents.list({ academicYearId: classGroup.academicYearId })
    const nonSchoolDates = new Set<string>()

    for (const event of calendarEvents) {
      const appliesToClass = event.scopeKind === CalendarEventScopeKind.School
        || (event.scopeKind === CalendarEventScopeKind.ClassGroup && event.scopeId === classGroup.id)
        || (event.scopeKind === CalendarEventScopeKind.GradeLevel && event.scopeId === classGroup.gradeLevelId)
      if (calendarEventBlocksTimetable(event) && appliesToClass) {
        let current = normalizeDate(event.startDate)
        const eventEndDate = normalizeDate(event.endDate)
        while (current <= eventEndDate) {
          nonSchoolDates.add(civilDateKey(current))
          current = nextUtcCalendarDate(current)
        }
      }
    }

    return nonSchoolDates
  }

  private async assertNoScheduleConflict({
    classGroupId,
    startsAt,
    endsAt,
    excludeLessonSessionId,
  }: {
    classGroupId: string
    startsAt: Date
    endsAt: Date
    excludeLessonSessionId?: string
  }): Promise<void> {
    await assertNoSessionConflict(this.repositories, {
      classGroupId,
      startsAt,
      endsAt,
      excludeSessionId: excludeLessonSessionId,
    })
  }

  private async requireLessonSession(lessonSessionId: string): Promise<LessonSession> {
    const lessonSession = await this.repositories.lessonSessions.findById(lessonSessionId)
    if (!lessonSession) {
      denyResourceAccess()
    }
    if (lessonSession.schoolId !== this.baseService.actor.schoolId) {
      denyResourceAccess()
    }
    return lessonSession
  }

  private async authorizeTimetableUpdate(classGroup: ClassGroup): Promise<void> {
    this.checkActorSchool(classGroup.schoolId)

    await this.baseService.access.timetable.assertUpdateClass(classGroup.id)
  }

  private async authorizeTimetableCreate(classGroup: ClassGroup): Promise<void> {
    this.checkActorSchool(classGroup.schoolId)

    await this.baseService.access.timetable.assertCreateClass(classGroup.id)
  }
}
