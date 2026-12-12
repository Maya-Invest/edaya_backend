import type { createCurriculumTestApp } from '../../edaya_backend/package/domain-service/tests/support/create-test-app'
import { createGuardianActorMetadata } from '../../edaya_backend/package/domain-authorization/src/index'
import {
  StaffMember,
  CalendarEvent,
} from '../../edaya_backend/package/domain-core/src/index'
type Fixture = Awaited<ReturnType<typeof createCurriculumTestApp>>
export async function schoolLifeReference(f: Fixture, teacher: Fixture['app']) {
  const staff = f.app
  const member = (await f.schoolRepositories.staffMembers.findById('staff-id'))!
  await f.schoolRepositories.staffMembers.save(
    new StaffMember({ ...member.data, firstName: 'Amina', lastName: 'Test' }),
  )
  const family = f.forActor(
    createGuardianActorMetadata({
      schoolId: 'eden',
      academicYearId: 'y1',
      guardianId: 'guardian-id',
      subjectId: 'family',
      requestId: 'school-life',
      authenticatedAt: new Date(),
    }),
  )
  const academicYearId = 'y1',
    studentId = 's1'
  const createdAt = new Date('2026-09-01T00:00:00Z')
  const event = {
    id: 'closed',
    schoolId: 'eden',
    academicYearId,
    title: ' School break ',
    kind: 'holiday',
    isNonSchoolDay: true,
    startDate: new Date('2026-12-24'),
    endDate: new Date('2026-12-25'),
    createdAt,
  }
  const entries = [
    event,
    {
      ...event,
      id: 'level',
      kind: 'other',
      scopeKind: 'grade_level',
      scopeId: 'g0',
      title: 'Level assembly',
      isNonSchoolDay: false,
    },
    {
      ...event,
      id: 'class-a',
      scopeKind: 'class_group',
      scopeId: 'a',
      kind: 'event',
      title: 'Family evening',
      location: 'Room 1',
      endDate: event.startDate,
      startTime: '16:30',
      endTime: '17:45',
      isNonSchoolDay: false,
    },
  ]
  const saved = []
  for (const input of entries)
    saved.push(
      (await staff.schedulingWorkflow.createCalendarEvent(input as any)).data,
    )
  const list = async (app: Fixture['app']) =>
    (
      await app.baseService.entities.calendarEvents.list({ academicYearId })
    ).map((row) => row.data)
  const changed = new CalendarEvent({
    ...entries[2],
    title: 'Open evening',
    location: null,
    description: 'Visit the class',
  } as any)
  await staff.baseService.entities.calendarEvents.save(changed)
  const events = {
    entries,
    saved,
    changed: changed.data,
    teacher: await list(teacher),
    family: await list(family),
  }
  const section = staff.studentWorkflow
  const profile = {
    id: 'health',
    studentId,
    bloodType: 'O+',
    allergies: ' Example ',
    emergencyProtocols: 'Call the office',
    createdAt,
    updatedAt: createdAt,
  }
  const health = (await section.upsertStudentHealthProfile(profile as any)).data
  const edited = (
    await section.upsertStudentHealthProfile({
      studentId,
      id: 'ignored',
      allergies: null,
      updatedAt: new Date('2026-09-02'),
    } as any)
  ).data
  const entry = {
    studentId,
    id: 'memo',
    body: ' Good work ',
    category: 'encouragement',
    title: ' Progress ',
    visibility: 'staff',
    createdAt,
    updatedAt: createdAt,
  }
  const note = (await section.createStudentNote(entry as any)).data
  const change = {
    noteId: entry.id,
    title: null,
    body: 'Well done',
    category: 'progress',
    visibility: 'admin_only',
  }
  const revised = (await section.updateStudentNote(change as any)).data
  const result = await staff.getStudentNotesWithAuthors({
    studentId,
    includeAuthors: true,
  })
  return {
    events,
    profile,
    health,
    edited,
    entry,
    note,
    change,
    revised,
    result,
  }
}
