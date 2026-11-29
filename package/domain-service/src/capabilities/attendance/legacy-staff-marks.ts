import type { AttendanceOccurrence, AttendanceSheet, AttendanceStatus, ClassGroup, LessonSession } from '@edaya/core'
import type { BaseSchoolService } from '../../services/base-school-service'
import type { AttendanceWorkflowRepositories } from '../../services/runtime/workflow-repository-catalog'
import { denyResourceAccess, resolveAuditActorId } from '@edaya/authorization'
import { AttendanceJustificationStatus, AttendanceMode, AttendanceRecord, AttendanceSheetKind, AttendanceSheetStatus, BusinessRuleViolationError, OccurrenceStatus, StudentClassEnrollmentStatus } from '@edaya/core'
import { pickWorkflowRepositories } from '../../services/runtime/workflow-repository-catalog'
import { BaseServiceWorkflow } from '../../services/workflows/base-service-workflow'
import { academicStateLock } from '../academics/marks-state'
import { ATTENDANCE_RECORDED_EVENT_KEY, runWorkflowNotifications } from '../notifications'
import { resolveAttendanceOccurrence, startSheet } from './occurrence'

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

/**
 * @deprecated The four staff record commands that predate the shared call. Each writes single marks
 * and marks the call submitted. Remove once web, mobile and seeding use `submitAttendance`.
 */
export class LegacyStaffAttendanceMarks extends BaseServiceWorkflow {
  private readonly repositories: AttendanceWorkflowRepositories

  constructor(base: BaseSchoolService) {
    super(base)
    this.repositories = pickWorkflowRepositories('attendance', base.repositories)
  }

  private withAcademicState<T>(operation: () => Promise<T>): Promise<T> {
    return this.baseService.atomicExecution.execute(operation, { lockKeys: [academicStateLock(this.baseService.actor.schoolId)] })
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
}
