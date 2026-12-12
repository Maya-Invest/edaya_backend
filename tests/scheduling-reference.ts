import {
  DayOfWeek,
  Resource,
  ResourceAssignment,
  ResourceKind,
  TeacherUnavailability,
  TeacherUnavailabilityRecurrence,
  PeriodDefinition,
  withShortName,
} from '../../edaya_backend/package/domain-core/src/index'
import { createTestStaffActor } from '../../edaya_backend/package/domain-service/tests/support/test-actor'
import type { createCurriculumTestApp } from '../../edaya_backend/package/domain-service/tests/support/create-test-app'
import seed from './schools.json'
type Fixture = Awaited<ReturnType<typeof createCurriculumTestApp>>
export async function schedulingReference(f: Fixture) {
  const schoolId = 'eden',
    academicYearId = 'y1',
    classGroupId = 'a',
    classSubjectId = 'literature-a'
  const app = f.forActor({
    ...createTestStaffActor(schoolId, 'staff-id'),
    academicYearId,
  })
  const c = app.schedulingWorkflow,
    e = app.baseService.entities
  const createdAt = new Date('2026-10-01')
  const room = new Resource(
    withShortName({
      schoolId,
      id: 'room',
      name: 'Room 7',
      capacity: 30,
      kind: ResourceKind.Location,
      createdAt,
    }),
  )
  await e.resources.save(room)
  const weekly = new TeacherUnavailability({
    teacherId: 'teacher-id',
    id: 'meeting',
    academicYearId,
    recurrence: TeacherUnavailabilityRecurrence.Weekly,
    dayOfWeek: DayOfWeek.Monday,
    startTime: '08:15',
    endTime: '08:30',
    effectiveFrom: new Date('2027-03-08'),
    effectiveUntil: new Date('2027-03-09'),
    reason: 'Meeting',
    createdAt,
  })
  await e.teacherUnavailabilities.save(weekly)
  const single = {
    id: 'workshop',
    schoolId,
    classGroupId,
    classSubjectId,
    title: 'Literature',
    startTime: '11:00',
    endTime: '11:45',
    specificDate: new Date('2027-03-02'),
    isRecurring: false,
    createdAt,
  }
  const schedule = await c.createSchedule(single)
  const instances = (
    await c.materializeSchedule({ scheduleId: single.id })
  ).map((v) => v.data)
  const revised = { ...single, title: 'Changed workshop', endTime: '11:50' }
  const changed = await c.saveSchedule({ schedule: revised })
  const persisted = (
    await f.schoolRepositories.lessonSessions.list({ scheduleId: single.id })
  ).map((v) => v.data)
  const allocation = new ResourceAssignment({
    id: 'resource-allocation',
    lessonSessionId: instances[0]!.id,
    resourceId: room.id,
    createdAt,
  })
  await e.resourceAssignments.save(allocation)
  const range = {
    academicYearId,
    classGroupId,
    startDate: '2027-03-01',
    endDate: '2027-03-15',
  }
  // The Staff calendar scenario already removed this closure.
  await e.calendarEvents.delete('closed')
  const workspace = await app.getClassTimetableWorkspace(range)
  await f.schoolRepositories.periodDefinitions.save(
    new PeriodDefinition(
      withShortName({
        ...seed[0].definitions[0],
        dayOfWeek: DayOfWeek.Monday,
        createdAt,
      }),
    ),
  )
  const dates = {
    ...range,
    startDate: new Date(range.startDate),
    endDate: new Date(range.endDate),
  }
  const space = await app.resolveTimetableSpace(dates)
  const parameters = {
    placementParameters: {
      periodsPerWeekByClassSubjectId: { [classSubjectId]: 1 },
    },
    options: {
      generationMode: 'free' as const,
      enforceWorkloadFulfillment: false,
    },
  }
  const generate = app.timetableGenerationWorkflow
  const generated = await generate.generateClassGroupTimetable({
    ...dates,
    ...parameters,
  })
  await e.teacherUnavailabilities.delete(weekly.id)
  const school = await generate.generateSchoolTimetable({
    academicYearId,
    startDate: dates.startDate,
    endDate: dates.endDate,
    classGroupIds: [classGroupId],
    ...parameters,
    options: { ...parameters.options, generationMode: 'weekly' as const },
  })
  const raw = (g: typeof generated) => ({
    ...g,
    sessions: g.sessions.map((s) => s.data),
  })
  await e.resourceAssignments.delete(allocation.id)
  await e.schedules.delete(single.id)
  const left = (
    await f.schoolRepositories.lessonSessions.findById(instances[0]!.id)
  )?.data
  return {
    single,
    schedule: schedule.data,
    instances,
    revised,
    changed: changed.data,
    persisted,
    room: room.data,
    weekly: weekly.data,
    allocation: allocation.data,
    range,
    workspace,
    space,
    parameters,
    generated: raw(generated),
    school: { ...school, classGroups: school.classGroups.map(raw) },
    left,
  }
}
