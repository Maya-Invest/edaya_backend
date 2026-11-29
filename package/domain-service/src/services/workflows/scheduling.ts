import type { AttendanceOccurrence, AttendanceSheet, AttendanceStatus, CalendarEventInput, ClassGroup, ScheduleInput } from '@edaya/core'
import type { BaseSchoolService } from '../base-school-service'
import type { SchedulingWorkflowRepositories } from '../runtime/workflow-repository-catalog'
import { denyResourceAccess, resolveAuditActorId } from '@edaya/authorization'
import { AttendanceJustificationStatus, AttendanceMode, AttendanceRecord, AttendanceSheetKind, AttendanceSheetStatus, BusinessRuleViolationError, CalendarEvent, calendarEventBlocksTimetable, CalendarEventScopeKind, civilDateKey, LessonSession, normalizeDate, OccurrenceStatus, Schedule, ScheduleKind, StudentClassEnrollmentStatus } from '@edaya/core'
import { academicStateLock } from '../../capabilities/academics/marks-state'
import { resolveAttendanceOccurrence, startSheet } from '../../capabilities/attendance/occurrence'
import { legacyAnchorSheetId } from '../../capabilities/attendance/sheets'
import { ATTENDANCE_RECORDED_EVENT_KEY, runWorkflowNotifications } from '../../capabilities/notifications'
import { materializeOccurrences } from '../../capabilities/scheduling/materialize-occurrences'

import { pickWorkflowRepositories } from '../runtime/workflow-repository-catalog'
import { BaseServiceWorkflow } from './base-service-workflow'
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

export interface RecordAttendanceInput {
  id: string
  studentId: string
  lessonSessionId: string
  status: AttendanceStatus
  createdAt?: Date
}

export interface RecordDailyAttendanceInput {
  id: string
  classGroupId: string
  studentId: string
  date: Date
  status: AttendanceStatus
  createdAt?: Date
}

export interface RecordLessonSessionAttendanceInput {
  lessonSessionId: string
  attendanceByStudent: Record<string, AttendanceStatus>
  createdAt?: Date
}

export interface RecordClassDailyAttendanceInput {
  classGroupId: string
  date: Date
  attendanceByStudent: Record<string, AttendanceStatus>
  createdAt?: Date
}

export type CreateScheduleInput = ScheduleInput
export type CreateCalendarEventInput = CalendarEventInput

export interface ReviewAttendanceJustificationInput {
  assessmentId?: string
  notes?: string | null
  studentId: string
  attendanceId?: string
  lessonSessionId?: string
  decision?: AttendanceJustificationStatus
  reason?: string
}

export interface RequestAttendanceJustificationInput {
  studentId: string
  attendanceId: string
  reason: string
}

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
    return this.withAcademicState(() => materializeOccurrences({
      list: () => this.repositories.lessonSessions.list({ scheduleId: schedule.id }),
      save: entity => this.baseService.entities.lessonSessions.save(entity),
      create: occurrence => new LessonSession({ ...occurrence, schoolId: schedule.schoolId, classGroupId: classGroup.id, scheduleId: schedule.id, classSubjectId: schedule.classSubjectId!, status: OccurrenceStatus.Pending, isException: false }),
      update: (existing, occurrence) => existing.copyWith({ ...occurrence, classSubjectId: schedule.classSubjectId! }),
      assertNoConflict: occurrence => this.assertNoScheduleConflict({ ...occurrence, classGroupId: classGroup.id, excludeLessonSessionId: occurrence.id }),
    }, { schedule, academicYear, displayLabel, nonSchoolDates, enforceConflicts: school.enforceScheduleConflicts }))
  }

  async recordAttendance({
    id,
    studentId,
    lessonSessionId,
    status,
    createdAt,
  }: RecordAttendanceInput): Promise<AttendanceRecord> {
    if (this.baseService.actor.kind === 'teacher')
      throw new BusinessRuleViolationError('ATTENDANCE_CALL_COMMAND_REQUIRED', 'Save attendance as a draft and submit the completed call')
    return this.withAcademicState(async () => {
      const lessonSession = await this.requireLessonSession(lessonSessionId)
      const classGroup = await this.requireClassGroup(lessonSession.classGroupId)
      await this.authorizeAttendanceRecord({
        classGroup,
        lessonSession,
        studentId,
      })
      await this.requireStudentInSchool(studentId, classGroup.schoolId)
      const createdBy = resolveAuditActorId(this.baseService.actor)
      const sheet = await this.openStaffSheet({ kind: AttendanceSheetKind.Lesson, lessonSessionId }, createdBy, createdAt)
      const record = await this.saveAttendanceRecord({
        id,
        studentId,
        sheet,
        at: lessonSession.startsAt,
        status,
        createdBy,
        createdAt,
      })
      await this.completeLessonSessionIfNeeded(lessonSession)
      await runWorkflowNotifications(this.baseService, ATTENDANCE_RECORDED_EVENT_KEY, {
        records: [record],
        schoolId: classGroup.schoolId,
      })
      return record
    })
  }

  async recordDailyAttendance({
    id,
    classGroupId,
    studentId,
    date,
    status,
    createdAt,
  }: RecordDailyAttendanceInput): Promise<AttendanceRecord> {
    if (this.baseService.actor.kind === 'teacher')
      throw new BusinessRuleViolationError('ATTENDANCE_CALL_COMMAND_REQUIRED', 'Save attendance as a draft and submit the completed call')
    return this.withAcademicState(async () => {
      const classGroup = await this.requireClassGroup(classGroupId)
      this.requireDailyAttendanceMode(classGroup)
      await this.authorizeAttendanceRecord({ classGroup, studentId })
      await this.requireStudentInSchool(studentId, classGroup.schoolId)
      await this.requireEnrollmentForClassGroup({ studentId, classGroupId: classGroup.id })
      const createdBy = resolveAuditActorId(this.baseService.actor)
      return this.withAcademicState(async () => {
        const sheet = await this.openStaffSheet({ kind: AttendanceSheetKind.Daily, classGroupId: classGroup.id, date }, createdBy, createdAt)
        const record = await this.saveAttendanceRecord({
          id,
          studentId,
          sheet,
          at: sheet.date,
          status,
          createdBy,
          createdAt,
        })
        await runWorkflowNotifications(this.baseService, ATTENDANCE_RECORDED_EVENT_KEY, {
          records: [record],
          schoolId: classGroup.schoolId,
        })
        return record
      })
    })
  }

  async recordLessonSessionAttendance({
    lessonSessionId,
    attendanceByStudent,
    createdAt,
  }: RecordLessonSessionAttendanceInput): Promise<AttendanceRecord[]> {
    if (this.baseService.actor.kind === 'teacher')
      throw new BusinessRuleViolationError('ATTENDANCE_CALL_COMMAND_REQUIRED', 'Save attendance as a draft and submit the completed call')
    return this.withAcademicState(async () => {
      const lessonSession = await this.requireLessonSession(lessonSessionId)
      const classGroup = await this.requireClassGroup(lessonSession.classGroupId)
      await this.authorizeAttendanceRecord({ classGroup, lessonSession })
      for (const studentId of Object.keys(attendanceByStudent)) {
        await this.requireStudentInSchool(studentId, classGroup.schoolId)
      }
      const createdBy = resolveAuditActorId(this.baseService.actor)
      return this.withAcademicState(async () => {
        const sheet = await this.openStaffSheet({ kind: AttendanceSheetKind.Lesson, lessonSessionId }, createdBy, createdAt)
        const records: AttendanceRecord[] = []
        for (const [studentId, status] of Object.entries(attendanceByStudent)) {
          records.push(await this.saveAttendanceRecord({
            id: `${studentId}-${lessonSessionId}`,
            studentId,
            sheet,
            at: lessonSession.startsAt,
            status,
            createdBy,
            createdAt,
          }))
        }
        await this.completeLessonSessionIfNeeded(lessonSession)
        await runWorkflowNotifications(this.baseService, ATTENDANCE_RECORDED_EVENT_KEY, {
          records,
          schoolId: classGroup.schoolId,
        })
        return records
      })
    })
  }

  async recordClassDailyAttendance({
    classGroupId,
    date,
    attendanceByStudent,
    createdAt,
  }: RecordClassDailyAttendanceInput): Promise<AttendanceRecord[]> {
    if (this.baseService.actor.kind === 'teacher')
      throw new BusinessRuleViolationError('ATTENDANCE_CALL_COMMAND_REQUIRED', 'Save attendance as a draft and submit the completed call')
    return this.withAcademicState(async () => {
      const classGroup = await this.requireClassGroup(classGroupId)
      this.requireDailyAttendanceMode(classGroup)
      await this.authorizeAttendanceRecord({ classGroup })
      for (const studentId of Object.keys(attendanceByStudent)) {
        await this.requireStudentInSchool(studentId, classGroup.schoolId)
        await this.requireEnrollmentForClassGroup({ studentId, classGroupId: classGroup.id })
      }
      const createdBy = resolveAuditActorId(this.baseService.actor)
      return this.withAcademicState(async () => {
        const sheet = await this.openStaffSheet({ kind: AttendanceSheetKind.Daily, classGroupId: classGroup.id, date }, createdBy, createdAt)
        const records: AttendanceRecord[] = []
        for (const [studentId, status] of Object.entries(attendanceByStudent)) {
          records.push(await this.saveAttendanceRecord({
            id: `${studentId}-${sheet.id}`,
            studentId,
            sheet,
            at: sheet.date,
            status,
            createdBy,
            createdAt,
          }))
        }
        await runWorkflowNotifications(this.baseService, ATTENDANCE_RECORDED_EVENT_KEY, {
          records,
          schoolId: classGroup.schoolId,
        })
        return records
      })
    })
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

  async reviewAttendanceJustification({
    studentId,
    attendanceId,
    lessonSessionId,
    assessmentId,
    decision,
    reason,
    notes,
  }: ReviewAttendanceJustificationInput): Promise<AttendanceRecord> {
    return this.withAcademicState(async () => {
      const supplied = [attendanceId, lessonSessionId, assessmentId].filter(Boolean)
      const sheetId = supplied.length === 1 ? legacyAnchorSheetId({ attendanceId, lessonSessionId, assessmentId }) : undefined
      if (!sheetId)
        throw new BusinessRuleViolationError('ATTENDANCE_ANCHOR_REQUIRED', 'Select exactly one lesson or daily attendance call')
      const existing = await this.repositories.attendance.findOne({ studentId, sheetId })
      if (!existing) {
        denyResourceAccess()
      }
      const record = existing.copyWith({
        justificationStatus: decision ?? AttendanceJustificationStatus.Excused,
        reason,
        notes: notes === undefined ? existing.notes : notes,
        updatedAt: new Date(),
        justifiedAt: new Date(),
        justifiedByStaffId: resolveAuditActorId(this.baseService.actor),
      })
      await this.baseService.entities.attendance.save(record)
      return record
    })
  }

  async requestAttendanceJustification({
    studentId,
    attendanceId,
    reason,
  }: RequestAttendanceJustificationInput): Promise<AttendanceRecord> {
    return this.withAcademicState(async () => {
      const existing = await this.repositories.attendance.findById(attendanceId)
      if (!existing || existing.studentId !== studentId) {
        denyResourceAccess()
      }
      const record = existing.copyWith({
        justificationStatus: AttendanceJustificationStatus.Pending,
        reason,
      })
      await this.baseService.entities.attendance.save(record)
      return record
    })
  }

  /**
   * Staff record marks directly: the call is opened (or reused) and marked submitted, so a
   * teacher's open draft for the same occurrence must go through corrections afterwards.
   */
  private async openStaffSheet(occurrence: AttendanceOccurrence, recordedBy: string | undefined, recordedAt?: Date): Promise<AttendanceSheet> {
    const context = await resolveAttendanceOccurrence(this.repositories, this.baseService.actor.schoolId, occurrence)
    const existing = await this.repositories.attendanceSheets.findById(context.sheetId)
    if (existing?.submitted)
      return existing
    const base = existing ?? startSheet(context)
    const at = recordedAt ?? new Date()
    const by = recordedBy ?? this.baseService.actor.kind
    const sheet = base.copyWith({
      status: AttendanceSheetStatus.Submitted,
      submittedAt: at,
      submittedBy: by,
      version: base.version + 1,
      history: [...base.history, { at: at.toISOString(), subjectId: by, action: 'staff_recorded', payload: {} }],
    })
    await this.baseService.entities.attendanceSheets.save(sheet)
    return sheet
  }

  private async saveAttendanceRecord({
    id,
    studentId,
    sheet,
    at,
    status,
    createdBy,
    createdAt,
  }: {
    id: string
    studentId: string
    sheet: AttendanceSheet
    at: Date
    status: AttendanceStatus
    createdBy?: string
    createdAt?: Date
  }): Promise<AttendanceRecord> {
    await this.requireStudent(studentId)
    await this.requireEnrollmentForClassGroup({ studentId, classGroupId: sheet.classGroupId, at })
    const existing = await this.repositories.attendance.findOne({ sheetId: sheet.id, studentId })
    const isCorrection = existing !== undefined && existing.status !== status
    const updatedAt = isCorrection ? (createdAt ?? new Date()) : existing?.updatedAt ?? createdAt
    const record = new AttendanceRecord({
      id: existing?.id ?? id,
      schoolId: sheet.schoolId,
      sheetId: sheet.id,
      studentId,
      status,
      justificationStatus: isCorrection ? AttendanceJustificationStatus.None : existing?.justificationStatus,
      reason: isCorrection ? undefined : existing?.reason,
      notes: isCorrection ? undefined : existing?.notes,
      justifiedAt: isCorrection ? undefined : existing?.justifiedAt,
      justifiedByStaffId: isCorrection ? undefined : existing?.justifiedByStaffId,
      correctedAt: isCorrection ? updatedAt : existing?.correctedAt,
      correctedByStaffId: isCorrection ? createdBy : existing?.correctedByStaffId,
      createdBy: existing?.createdBy ?? createdBy,
      createdAt: existing?.createdAt ?? createdAt,
      updatedAt,
    })
    await this.baseService.entities.attendance.save(record)
    return record
  }

  private async completeLessonSessionIfNeeded(lessonSession: LessonSession): Promise<void> {
    if (lessonSession.status !== OccurrenceStatus.Pending) {
      return
    }
    const updated = lessonSession.copyWith({ status: OccurrenceStatus.Completed })
    await this.baseService.entities.lessonSessions.save(updated)
  }

  private requireDailyAttendanceMode(classGroup: ClassGroup): void {
    if (classGroup.attendanceMode !== AttendanceMode.Daily) {
      throw new BusinessRuleViolationError('DAILY_ATTENDANCE_MODE_REQUIRED', `Class group ${classGroup.id} is not configured for daily attendance`)
    }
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

  private async requireStudentInSchool(studentId: string, schoolId: string): Promise<void> {
    const student = await this.repositories.students.findById(studentId)
    if (!student || student.schoolId !== schoolId) {
      denyResourceAccess()
    }
  }

  private async requireEnrollmentForClassGroup({
    studentId,
    classGroupId,
    at,
  }: {
    studentId: string
    classGroupId: string
    at?: Date
  }): Promise<void> {
    const enrollments = await this.repositories.enrollments.list({
      studentId,
      classGroupId,
      ...(at ? {} : { status: StudentClassEnrollmentStatus.Active }),
    })
    if (!enrollments.some(row => !at || (row.enrolledAt <= at && (!row.endedAt || at < row.endedAt)))) {
      throw new BusinessRuleViolationError('ACTIVE_ENROLLMENT_REQUIRED', `Student ${studentId} does not have an active enrollment in classGroup ${classGroupId}`)
    }
  }

  private async authorizeAttendanceRecord({
    classGroup,
    lessonSession,
    studentId,
  }: {
    classGroup: ClassGroup
    lessonSession?: LessonSession
    studentId?: string
  }): Promise<void> {
    await this.baseService.access.attendance.assertRecord({ classGroupId: classGroup.id, lessonSessionId: lessonSession?.id, studentId })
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
