import type { TeacherAssignmentInput } from '@edaya/core'
import { AcademicPeriod, Assessment, AssessmentKind, AttendanceJustificationStatus, AttendanceMode, AttendanceStatus, BusinessRuleViolationError, CalendarEventKind, CalendarEventScopeKind, DayOfWeek, LessonSession, MessageDeliveryRecipientKind, OccurrenceStatus, ScheduleKind, TeacherAssignment, TeacherAssignmentKind, TeacherAssignmentStatus, withShortName } from '@edaya/core'
import { RecordingNotificationGateway } from '@edaya/core/testing'
import {
  describe,
  expect,
  test,
} from 'bun:test'
import { ATTENDANCE_RECORDED_EVENT_KEY } from '../../../src/capabilities/notifications'
import { dailyMark, lessonMark } from '../../support/attendance-marks'
import {
  createSchedulingContext,
} from './scheduling-workflow-context'

describe('SchoolService scheduling workflows', () => {
  test('materializeSchedule upserts lesson sessions for a single schedule', async () => {
    const { lessonSessions, service } = await createSchedulingContext({
      schedules: [
        {
          id: 'sched-thu',
          schoolId: 'sch1',
          classGroupId: 'cg_daily',
          scheduleKind: ScheduleKind.Lesson,
          title: 'Math',
          isRecurring: true,
          dayOfWeek: DayOfWeek.Thursday,
          startTime: '08:00',
          endTime: '09:00',
          classSubjectId: 'cs1',
        },
      ],
    })

    const result = await service.schedulingWorkflow.materializeSchedule({ scheduleId: 'sched-thu' })

    expect(result.length).toBeGreaterThan(0)
    expect(Boolean(await lessonSessions.findById('sched-thu:2026-05-28'))).toBe(true)
    expect(result.find(session => session.id === 'sched-thu:2026-05-28')?.displayLabel).toBe('Math')
  })

  test('materializeSchedule skips non-school days that apply to the class', async () => {
    const { lessonSessions, service } = await createSchedulingContext({
      schedules: [
        {
          id: 'sched-thu',
          schoolId: 'sch1',
          classGroupId: 'cg_daily',
          scheduleKind: ScheduleKind.Lesson,
          title: 'Math',
          isRecurring: true,
          dayOfWeek: DayOfWeek.Thursday,
          startTime: '08:00',
          endTime: '09:00',
          classSubjectId: 'cs1',
        },
        {
          id: 'sched-fri',
          schoolId: 'sch1',
          classGroupId: 'cg_daily',
          scheduleKind: ScheduleKind.Lesson,
          title: 'History',
          isRecurring: true,
          dayOfWeek: DayOfWeek.Friday,
          startTime: '09:00',
          endTime: '10:00',
          classSubjectId: 'cs3',
        },
      ],
      calendarEvents: [
        {
          id: 'holiday-grade',
          schoolId: 'sch1',
          academicYearId: 'ay1',
          title: 'Grade break',
          kind: CalendarEventKind.Break,
          isNonSchoolDay: true,
          scopeKind: CalendarEventScopeKind.GradeLevel,
          scopeId: 'grade1',
          startDate: new Date('2026-05-29T00:00:00Z'),
          endDate: new Date('2026-05-29T00:00:00Z'),
        },
      ],
    })

    await service.schedulingWorkflow.materializeSchedule({ scheduleId: 'sched-thu' })
    await service.schedulingWorkflow.materializeSchedule({ scheduleId: 'sched-fri' })

    expect(Boolean(await lessonSessions.findById('sched-thu:2026-05-28'))).toBe(true)
    expect(Boolean(await lessonSessions.findById('sched-fri:2026-05-29'))).toBe(false)
  })

  test('materializeSchedule completes across a full academic year including DST spring-forward', async () => {
    const { lessonSessions, service } = await createSchedulingContext({
      schedules: [
        {
          id: 'sched-mon',
          schoolId: 'sch1',
          classGroupId: 'cg_daily',
          scheduleKind: ScheduleKind.Lesson,
          title: 'Math',
          isRecurring: true,
          dayOfWeek: DayOfWeek.Monday,
          startTime: '08:00',
          endTime: '09:00',
          classSubjectId: 'cs1',
        },
      ],
      academicYear: {
        startDate: new Date('2025-09-01T00:00:00Z'),
        endDate: new Date('2026-07-03T00:00:00Z'),
      },
    })

    const result = await service.schedulingWorkflow.materializeSchedule({ scheduleId: 'sched-mon' })

    expect(result.length).toBeGreaterThan(40)
    expect(Boolean(await lessonSessions.findById('sched-mon:2026-03-09'))).toBe(true)
    expect(Boolean(await lessonSessions.findById('sched-mon:2026-03-16'))).toBe(true)
  })

  test('recordDailyAttendance creates a daily attendance occurrence and record through managed services', async () => {
    const { repositories, attendanceSheets, service } = await createSchedulingContext()

    const result = await service.legacyStaffAttendanceWorkflow.recordDailyAttendance({
      id: 'att1',
      classGroupId: 'cg_daily',
      studentId: 'stu1',
      date: new Date('2026-05-28T12:00:00Z'),
      status: AttendanceStatus.Present,
    })

    expect(result.id).toBe('att1')
    expect(result.sheetId).toBe('daily:cg_daily:2026-05-28')
    expect(Boolean(await attendanceSheets.findById('daily:cg_daily:2026-05-28'))).toBe(true)
    expect(await repositories.attendanceSheets.findById('daily:cg_daily:2026-05-28')).toMatchObject({ id: 'daily:cg_daily:2026-05-28', status: 'submitted' })
    expect((await repositories.attendance.findById(result.id))?.data).toEqual(result.data)
  })

  test('recordDailyAttendance reuses an existing daily attendance occurrence', async () => {
    const { repositories, service } = await createSchedulingContext({ existingDailyAttendance: true })

    const result = await service.legacyStaffAttendanceWorkflow.recordDailyAttendance({
      id: 'att1',
      classGroupId: 'cg_daily',
      studentId: 'stu1',
      date: new Date('2026-05-28T12:00:00Z'),
      status: AttendanceStatus.Present,
    })

    expect(result.sheetId).toBe('daily:cg_daily:2026-05-28')
    expect(await repositories.attendanceSheets.count()).toBe(1)
    expect((await repositories.attendance.findById(result.id))?.data).toEqual(result.data)
  })

  test('recordDailyAttendance rejects non-daily class groups', async () => {
    const { service } = await createSchedulingContext({ classGroupAttendanceMode: AttendanceMode.Session })

    await expect(service.legacyStaffAttendanceWorkflow.recordDailyAttendance({
      id: 'att1',
      classGroupId: 'cg_daily',
      studentId: 'stu1',
      date: new Date('2026-05-28T12:00:00Z'),
      status: AttendanceStatus.Present,
    })).rejects.toBeInstanceOf(BusinessRuleViolationError)
  })

  test('recordAttendance rejects correcting reviewed attendance', async () => {
    const { service } = await createSchedulingContext({
      existingAttendance: {
        id: 'stu1-ses1',
        studentId: 'stu1',
        status: AttendanceStatus.Absent,
        justificationStatus: AttendanceJustificationStatus.Excused,
        justifiedAt: new Date('2026-05-28T08:00:00Z'),
        justifiedByStaffId: 'staff1',
      },
    })

    await expect(service.legacyStaffAttendanceWorkflow.recordAttendance({
      id: 'stu1-ses1',
      studentId: 'stu1',
      lessonSessionId: 'ses1',
      status: AttendanceStatus.Present,
    })).rejects.toThrow('Reviewed attendance must not be corrected without a reopen workflow')
  })

  test('recordAttendance enqueues guardian notifications for absent or late statuses', async () => {
    const gateway = new RecordingNotificationGateway()
    const { service } = await createSchedulingContext({ notificationGateway: gateway })

    await service.legacyStaffAttendanceWorkflow.recordAttendance({
      id: 'stu1-ses1',
      studentId: 'stu1',
      lessonSessionId: 'ses1',
      status: AttendanceStatus.Absent,
    })

    expect(gateway.enqueued).toHaveLength(1)
    expect(gateway.enqueued[0]).toMatchObject({
      schoolId: 'sch1',
      kind: 'event',
      eventKey: ATTENDANCE_RECORDED_EVENT_KEY,
      recipients: [{ kind: MessageDeliveryRecipientKind.Guardian, id: 'gua1' }],
    })
  })

  test('recordDailyAttendance enqueues guardian notifications for absent or late statuses', async () => {
    const gateway = new RecordingNotificationGateway()
    const { service } = await createSchedulingContext({ notificationGateway: gateway })

    await service.legacyStaffAttendanceWorkflow.recordDailyAttendance({
      id: 'stu1-cg_daily:2026-05-28',
      classGroupId: 'cg_daily',
      studentId: 'stu1',
      date: new Date('2026-05-28T12:00:00Z'),
      status: AttendanceStatus.Late,
    })

    expect(gateway.enqueued).toHaveLength(1)
    expect(gateway.enqueued[0]?.eventKey).toBe(ATTENDANCE_RECORDED_EVENT_KEY)
    expect(gateway.enqueued[0]?.recipients).toEqual([{ kind: MessageDeliveryRecipientKind.Guardian, id: 'gua1', subjectId: 'subject:gua1' }])
  })

  test('recordLessonSessionAttendance enqueues guardian notifications for absent or late statuses', async () => {
    const gateway = new RecordingNotificationGateway()
    const { service } = await createSchedulingContext({ notificationGateway: gateway })

    await service.legacyStaffAttendanceWorkflow.recordLessonSessionAttendance({
      lessonSessionId: 'ses1',
      attendanceByStudent: { stu1: AttendanceStatus.Absent },
    })

    expect(gateway.enqueued).toHaveLength(1)
    expect(gateway.enqueued[0]).toMatchObject({
      schoolId: 'sch1',
      kind: 'event',
      eventKey: ATTENDANCE_RECORDED_EVENT_KEY,
      recipients: [{ kind: MessageDeliveryRecipientKind.Guardian, id: 'gua1' }],
    })
  })

  test('recordLessonSessionAttendance records each student through managed attendance', async () => {
    const { repositories, service } = await createSchedulingContext()

    const result = await service.legacyStaffAttendanceWorkflow.recordLessonSessionAttendance({
      lessonSessionId: 'ses1',
      attendanceByStudent: { stu1: AttendanceStatus.Late },
    })

    expect(result).toHaveLength(1)
    expect(result[0]?.id).toBe('stu1-ses1')
    expect(result[0]?.status).toBe(AttendanceStatus.Late)
    expect((await repositories.attendance.findById(result[0]!.id))?.data).toEqual(result[0]?.data)
  })

  test('cancelLessonSession marks a pending lesson session as cancelled', async () => {
    const { repositories, service } = await createSchedulingContext()

    const result = await service.schedulingWorkflow.cancelLessonSession({ lessonSessionId: 'ses1' })

    expect(result.status).toBe(OccurrenceStatus.Cancelled)
    expect(result.isException).toBe(true)
    expect(await repositories.lessonSessions.findById('ses1')).toMatchObject({ id: 'ses1', status: OccurrenceStatus.Cancelled, isException: true })
  })

  test('rescheduleOccurrence updates lesson session times and marks exception', async () => {
    const { repositories, service } = await createSchedulingContext()
    const startsAt = new Date('2026-05-29T10:00:00Z')
    const endsAt = new Date('2026-05-29T11:00:00Z')

    const result = await service.schedulingWorkflow.rescheduleOccurrence({
      lessonSessionId: 'ses1',
      startsAt,
      endsAt,
    })

    expect(result.startsAt).toEqual(startsAt)
    expect(result.endsAt).toEqual(endsAt)
    expect(result.isException).toBe(true)
    expect(await repositories.lessonSessions.findById('ses1')).toMatchObject({ id: 'ses1', startsAt, endsAt, isException: true })
  })

  test('recordClassDailyAttendance records class attendance through a daily occurrence', async () => {
    const { repositories, service } = await createSchedulingContext()

    const result = await service.legacyStaffAttendanceWorkflow.recordClassDailyAttendance({
      classGroupId: 'cg_daily',
      date: new Date('2026-05-28T12:00:00Z'),
      attendanceByStudent: { stu1: AttendanceStatus.Absent },
    })

    expect(result).toHaveLength(1)
    expect(result[0]?.id).toBe('stu1-daily:cg_daily:2026-05-28')
    expect(result[0]?.status).toBe(AttendanceStatus.Absent)
    expect(await repositories.attendanceSheets.findById('daily:cg_daily:2026-05-28')).toMatchObject({ id: 'daily:cg_daily:2026-05-28', status: 'submitted' })
    expect((await repositories.attendance.findById(result[0]!.id))?.data).toEqual(result[0]?.data)
  })

  test('saveSchedule creates a schedule and materializes occurrences', async () => {
    const schedules: any[] = []
    const { lessonSessions, service } = await createSchedulingContext({ schedules })

    const schedule = await service.schedulingWorkflow.saveSchedule({
      schedule: {
        id: 'sched-save',
        schoolId: 'sch1',
        classGroupId: 'cg_daily',
        scheduleKind: ScheduleKind.Lesson,
        title: 'Science',
        isRecurring: true,
        dayOfWeek: DayOfWeek.Thursday,
        startTime: '10:00',
        endTime: '11:00',
        classSubjectId: 'cs2',
      },
    })

    expect(schedule.id).toBe('sched-save')
    expect(Boolean(await lessonSessions.findById('sched-save:2026-05-28'))).toBe(true)
  })

  test('createCalendarEvent persists calendar entries', async () => {
    const calendarEvents: any[] = []
    const { repositories, service } = await createSchedulingContext({ calendarEvents })

    const event = await service.schedulingWorkflow.createCalendarEvent({
      id: 'event-1',
      schoolId: 'sch1',
      academicYearId: 'ay1',
      title: 'Sports day',
      kind: CalendarEventKind.Event,
      startDate: new Date('2026-06-01T00:00:00Z'),
      endDate: new Date('2026-06-01T00:00:00Z'),
    })

    expect(event.id).toBe('event-1')
    expect(await repositories.calendarEvents.count()).toBe(1)
  })

  test('materializeSchedule resyncs pending non-exception lesson sessions', async () => {
    const existing = new LessonSession({
      id: 'sched-thu:2026-05-28',
      schoolId: 'sch1',
      classGroupId: 'cg_daily',
      scheduleId: 'sched-thu',
      classSubjectId: 'cs1',
      displayLabel: 'Old label',
      status: OccurrenceStatus.Pending,
      isException: false,
      startsAt: new Date('2026-05-28T07:00:00.000Z'),
      endsAt: new Date('2026-05-28T08:00:00.000Z'),
    })
    const { lessonSessions, service } = await createSchedulingContext({
      extraLessonSessions: { 'sched-thu:2026-05-28': existing },
      schedules: [{
        id: 'sched-thu',
        schoolId: 'sch1',
        classGroupId: 'cg_daily',
        scheduleKind: ScheduleKind.Lesson,
        title: 'Math',
        isRecurring: true,
        dayOfWeek: DayOfWeek.Thursday,
        startTime: '08:00',
        endTime: '09:00',
        classSubjectId: 'cs1',
      }],
      academicYear: {
        startDate: new Date('2026-05-28T00:00:00Z'),
        endDate: new Date('2026-05-28T23:59:59Z'),
      },
    })

    const result = await service.schedulingWorkflow.materializeSchedule({ scheduleId: 'sched-thu' })

    expect(result).toHaveLength(1)
    expect((await lessonSessions.findById('sched-thu:2026-05-28'))?.displayLabel).toBe('Math')
    expect((await lessonSessions.findById('sched-thu:2026-05-28'))?.startsAt.toISOString()).toBe('2026-05-28T08:00:00.000Z')
  })

  test('materializeSchedule names the teachers assigned to the subject on each lesson', async () => {
    const stale = new LessonSession({
      id: 'sched-thu:2026-05-28',
      schoolId: 'sch1',
      classGroupId: 'cg_daily',
      scheduleId: 'sched-thu',
      classSubjectId: 'cs1',
      displayLabel: 'Math',
      timetableTeacherIds: ['former'],
      status: OccurrenceStatus.Pending,
      isException: false,
      startsAt: new Date('2026-05-28T08:00:00.000Z'),
      endsAt: new Date('2026-05-28T09:00:00.000Z'),
    })
    const { lessonSessions, repositories, service } = await createSchedulingContext({
      extraLessonSessions: { [stale.id]: stale },
      schedules: [
        { id: 'sched-thu', schoolId: 'sch1', classGroupId: 'cg_daily', scheduleKind: ScheduleKind.Lesson, title: 'Math', isRecurring: true, dayOfWeek: DayOfWeek.Thursday, startTime: '08:00', endTime: '09:00', classSubjectId: 'cs1' },
        { id: 'sched-wed', schoolId: 'sch1', classGroupId: 'cg_daily', scheduleKind: ScheduleKind.Lesson, title: 'Math', isRecurring: false, specificDate: new Date('2026-05-27'), startTime: '10:00', endTime: '11:00', classSubjectId: 'cs1' },
      ],
      academicYear: { startDate: new Date('2026-05-27T00:00:00Z'), endDate: new Date('2026-05-28T23:59:59Z') },
    })
    const assignment = (id: string, changes: Partial<TeacherAssignmentInput>) => repositories.teacherAssignments.save(new TeacherAssignment({ id, teacherId: id, academicYearId: 'ay1', kind: TeacherAssignmentKind.Subject, classSubjectId: 'cs1', status: TeacherAssignmentStatus.Active, ...changes }))
    await assignment('current', {})
    await assignment('from-thursday', { startsAt: new Date('2026-05-28T00:00:00Z') })
    await assignment('ended', { endsAt: new Date('2026-05-01T00:00:00Z') })
    await assignment('ended-status', { status: TeacherAssignmentStatus.Ended, endsAt: new Date('2026-12-31T00:00:00Z') })
    await assignment('other-subject', { classSubjectId: 'cs2' })
    await assignment('homeroom', { kind: TeacherAssignmentKind.Homeroom, classSubjectId: undefined, classGroupId: 'cg_daily' })

    await service.schedulingWorkflow.materializeSchedule({ scheduleId: 'sched-wed' })
    await service.schedulingWorkflow.materializeSchedule({ scheduleId: 'sched-thu' })

    expect((await lessonSessions.findById('sched-wed:2026-05-27'))?.timetableTeacherIds).toEqual(['current'])
    // A resync replaces the teachers named when the lesson was first materialized.
    expect((await lessonSessions.findById('sched-thu:2026-05-28'))?.timetableTeacherIds).toEqual(['current', 'from-thursday'])
  })

  test('materializeSchedule rejects overlapping occurrences when conflict enforcement is enabled', async () => {
    const { service } = await createSchedulingContext({
      enforceScheduleConflicts: true,
      extraLessonSessions: {
        'blocking-session': new LessonSession({
          id: 'blocking-session',
          schoolId: 'sch1',
          classGroupId: 'cg_daily',
          scheduleId: 'sched-other',
          classSubjectId: 'cs2',
          displayLabel: 'Science',
          status: OccurrenceStatus.Pending,
          isException: false,
          startsAt: new Date('2026-05-28T08:30:00.000Z'),
          endsAt: new Date('2026-05-28T09:30:00.000Z'),
        }),
      },
      schedules: [{
        id: 'sched-thu',
        schoolId: 'sch1',
        classGroupId: 'cg_daily',
        scheduleKind: ScheduleKind.Lesson,
        title: 'Math',
        isRecurring: true,
        dayOfWeek: DayOfWeek.Thursday,
        startTime: '08:00',
        endTime: '09:00',
        classSubjectId: 'cs1',
      }],
      academicYear: {
        startDate: new Date('2026-05-28T00:00:00Z'),
        endDate: new Date('2026-05-28T23:59:59Z'),
      },
    })

    await expect(service.schedulingWorkflow.materializeSchedule({ scheduleId: 'sched-thu' }))
      .rejects
      .toBeInstanceOf(BusinessRuleViolationError)
  })

  test('cancelLessonSession is idempotent for already cancelled sessions', async () => {
    const { lessonSessions, service } = await createSchedulingContext()
    await lessonSessions.save(new LessonSession({
      id: 'ses1',
      schoolId: 'sch1',
      classGroupId: 'cg_daily',
      scheduleId: 'sched-1',
      classSubjectId: 'cs1',
      displayLabel: 'Math',
      status: OccurrenceStatus.Cancelled,
      isException: true,
      startsAt: new Date('2026-05-28T08:00:00Z'),
      endsAt: new Date('2026-05-28T09:00:00Z'),
    }))

    const result = await service.schedulingWorkflow.cancelLessonSession({ lessonSessionId: 'ses1' })

    expect(result.status).toBe(OccurrenceStatus.Cancelled)
  })

  test('requestAttendanceJustification and reviewAttendanceJustification update records', async () => {
    const attendance = {
      id: 'stu1-ses1',
      studentId: 'stu1',
      status: AttendanceStatus.Absent,
    }
    const { service } = await createSchedulingContext({ existingAttendance: attendance })

    const requested = await service.attendanceWorkflow.requestJustification({
      studentId: 'stu1',
      attendanceId: 'stu1-ses1',
      reason: 'Medical appointment',
    })
    expect(requested.justificationStatus).toBe(AttendanceJustificationStatus.Pending)

    const reviewed = await service.attendanceWorkflow.reviewJustification({
      studentId: 'stu1',
      lessonSessionId: 'ses1',
      decision: AttendanceJustificationStatus.Excused,
      reason: 'Approved',
    })
    expect(reviewed.justificationStatus).toBe(AttendanceJustificationStatus.Excused)
    expect(reviewed.justifiedByStaffId).toBe('user1')
  })

  test('recordClassDailyAttendance rejects students without active enrollments', async () => {
    const { service } = await createSchedulingContext({ activeEnrollment: false })

    await expect(service.legacyStaffAttendanceWorkflow.recordClassDailyAttendance({
      classGroupId: 'cg_daily',
      date: new Date('2026-05-28T12:00:00.000Z'),
      attendanceByStudent: { stu1: AttendanceStatus.Present },
    })).rejects.toBeInstanceOf(BusinessRuleViolationError)
  })

  test('reviews all occurrence anchors, retains notes on omission, clears null and uses server audit time', async () => {
    const { service, repositories } = await createSchedulingContext({ existingDailyAttendance: true })
    await repositories.academicPeriods.save(new AcademicPeriod(withShortName({ id: 'review-period', schoolId: 'sch1', academicYearId: 'ay1', name: 'Term', startDate: new Date('2026-01-01'), endDate: new Date('2026-12-31') })))
    await repositories.assessments.save(new Assessment({ id: 'assessment-review', classGroupId: 'cg_daily', classSubjectId: 'cs1', periodId: 'review-period', title: 'Assessment', kind: AssessmentKind.Quiz, maxScore: 20, startsAt: new Date('2026-05-28T10:00:00Z'), endsAt: new Date('2026-05-28T11:00:00Z') }))
    // Both legacy daily id forms and lesson ids still address a call; assessments have none.
    await dailyMark(repositories, { schoolId: 'sch1', classGroupId: 'cg_daily', date: new Date('2026-05-28') }, { id: 'review-daily', studentId: 'stu1', status: AttendanceStatus.Absent, notes: 'Retained note' })
    await lessonMark(repositories, 'ses1', { id: 'review-lesson', studentId: 'stu1', status: AttendanceStatus.Absent, notes: 'Retained note' })
    for (const [index, anchor] of [{ attendanceId: 'cg_daily:2026-05-28' }, { lessonSessionId: 'ses1' }, { attendanceId: 'daily:cg_daily:2026-05-28' }].entries()) {
      if (index === 2)
        await repositories.attendance.save((await repositories.attendance.findById('review-daily'))!.copyWith({ justificationStatus: AttendanceJustificationStatus.None, justifiedAt: undefined, justifiedByStaffId: undefined, reason: undefined, notes: 'Retained note' }))
      const reviewed = await service.attendanceWorkflow.reviewJustification({ studentId: 'stu1', ...anchor, decision: AttendanceJustificationStatus.Excused, reason: 'Reviewed reason', ...(index % 2 ? { notes: null } : {}), ...{ reviewedAt: new Date('1900-01-01') } })
      expect(reviewed.notes).toBe(index % 2 ? undefined : 'Retained note')
      expect(reviewed.justifiedByStaffId).toBe('user1')
      expect(reviewed.justifiedAt!.getFullYear()).toBeGreaterThan(1900)
    }
    await expect(service.attendanceWorkflow.reviewJustification({ studentId: 'stu1', lessonSessionId: 'ses1', assessmentId: 'assessment-review', reason: 'Ambiguous' })).rejects.toMatchObject({ code: 'ATTENDANCE_ANCHOR_REQUIRED' })
    await expect(service.attendanceWorkflow.reviewJustification({ studentId: 'stu1', assessmentId: 'assessment-review', reason: 'No call' })).rejects.toMatchObject({ code: 'ATTENDANCE_ANCHOR_REQUIRED' })
  })
})
