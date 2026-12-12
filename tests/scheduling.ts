import assert from 'node:assert/strict'
import type { createSchoolClient } from '../../edaya_frontend/.generated/api-client/src/index'
type Client = ReturnType<typeof createSchoolClient>

function lessons(rows: any[]) {
  return rows.map(({ createdAt, ...v }) => {
    assert.ok(Number.isFinite(Date.parse(createdAt)))
    return v
  })
}
async function read(set: any, row: any) {
  const filter = { id: row.id }
  assert.deepEqual(await set.get(row.id), row)
  assert.deepEqual(await set.one(filter), row)
  assert.deepEqual(await set.count(filter), { count: 1 })
  assert.deepEqual(await set.list(filter), [row])
}
async function batch(set: any, input: any) {
  assert.deepEqual(await set.batchSave({ entities: [input] }), {
    ids: [input.id],
  })
  assert.deepEqual(await set.get(input.id), input)
  await set.batchDelete({ ids: [input.id] })
  assert.equal((await set.count({ id: input.id })).count, 0)
}
export async function verifyScheduling(
  staff: Client,
  teacher: Client,
  guardian: Client,
  r: any,
) {
  const c = staff.commands,
    e = staff.entities
  await assert.rejects(teacher.commands.createSchedule(r.single), {
    status: 403,
  })
  await assert.rejects(guardian.entities.resources.list({}), { status: 403 })
  await assert.rejects(e.resources.save({ ...r.room, schoolId: 'other' }), {
    status: 403,
  })
  await assert.rejects(
    e.teacherUnavailabilities.save({
      ...r.weekly,
      effectiveFrom: '2025-02-01',
      effectiveUntil: '2025-04-01',
    }),
    { code: 'TEACHER_UNAVAILABILITY_OUTSIDE_ACADEMIC_YEAR' },
  )
  assert.deepEqual(await e.teacherUnavailabilities.save(r.weekly), r.weekly)
  await read(e.teacherUnavailabilities, r.weekly)
  assert.deepEqual(await e.resources.save(r.room), r.room)
  await read(e.resources, r.room)
  const created = await c.createSchedule({ ...r.single, dayOfWeek: null })
  assert.deepEqual(created, r.schedule)
  await read(e.schedules, r.schedule)
  const instances = await c.materializeSchedule({ scheduleId: created.id })
  assert.deepEqual(lessons(instances), lessons(r.instances))
  assert.deepEqual(await c.saveSchedule({ schedule: r.revised }), r.changed)
  const existing = await e.lessonSessions.get(instances[0]!.id)
  assert.deepEqual(lessons([existing]), lessons(r.persisted))
  assert.equal(existing.createdAt, instances[0]!.createdAt)
  assert.deepEqual(await c.materializeSchedule({ scheduleId: created.id }), [
    existing,
  ])
  assert.deepEqual(await e.resourceAssignments.save(r.allocation), r.allocation)
  await read(e.resourceAssignments, r.allocation)
  await assert.rejects(
    e.resourceAssignments.save({ ...r.allocation, id: 'duplicate' }),
    { code: 'RESOURCE_ALREADY_ASSIGNED_TO_LESSON_SESSION' },
  )
  await assert.rejects(e.resources.delete({ id: r.room.id }), {
    code: 'RESOURCE_HAS_DEPENDENCIES',
  })
  const ws = await staff.queries.getClassTimetableWorkspace(r.range)
  assert.deepEqual(Object.keys(ws).sort(), Object.keys(r.workspace).sort())
  for (const key of [
    'timetableEventsRaw',
    'resourceAssignmentsRaw',
    'resourcesRaw',
    'schedulesRaw',
    'teacherAssignmentsRaw',
    'teachersRaw',
  ] as const)
    assert.deepEqual(ws[key], r.workspace[key], key)
  assert.deepEqual(
    lessons(ws.lessonSessionsRaw),
    lessons(r.workspace.lessonSessionsRaw),
  )
  for (const key of [
    'classSubjectsRaw',
    'subjectsRaw',
    'calendarEventsRaw',
    'subjectMattersRaw',
  ] as const)
    assert.deepEqual(
      ws[key].map((v) => v.id).sort(),
      r.workspace[key].map((v: any) => v.id).sort(),
      key,
    )
  await assert.rejects(teacher.queries.getClassTimetableWorkspace(r.range), {
    status: 403,
  })
  await assert.rejects(
    staff.queries.getClassTimetableWorkspace({
      ...r.range,
      academicYearId: 'y2',
    }),
    { status: 403 },
  )
  await batch(e.resources, { ...r.room, id: 'other-room' })
  await batch(e.teacherUnavailabilities, { ...r.weekly, id: 'other-rule' })
  await batch(e.resourceAssignments, {
    id: 'assigned-to-class',
    resourceId: r.room.id,
    classGroupId: 'a',
    createdAt: r.room.createdAt,
  })
  await batch(e.schedules, { ...r.schedule, id: 'other-schedule' })
  assert.deepEqual(await e.schedules.save(r.changed), r.changed)
  const space = await staff.queries.resolveTimetableSpace(r.range)
  assert.deepEqual(space, r.space)
  const proposal = { ...r.range, ...r.parameters }
  const normalize = (result: any) => ({
    ...result,
    sessions: lessons(result.sessions).map(({ id, ...row }) => {
      assert.match(id, /^[a-f0-9-]{36}$/)
      return row
    }),
  })
  await assert.rejects(teacher.commands.generateClassGroupTimetable(proposal), {
    status: 403,
  })
  await assert.rejects(
    c.generateClassGroupTimetable({
      ...proposal,
      options: { ...r.parameters.options, enforceWorkloadFulfillment: true },
    }),
    { code: 'TIMETABLE_WORKLOAD_UNSATISFIED' },
  )
  const generated = await c.generateClassGroupTimetable(proposal)
  assert.deepEqual(normalize(generated), normalize(r.generated))
  for (const session of generated.sessions)
    assert.deepEqual(await e.lessonSessions.get(session.id), session)
  await e.teacherUnavailabilities.delete({ id: r.weekly.id })
  const { classGroupId, ...schoolRequest } = proposal
  const request = {
    ...schoolRequest,
    options: { ...r.parameters.options, generationMode: 'weekly' as const },
    classGroupIds: [classGroupId],
  }
  await assert.rejects(
    c.generateSchoolTimetable({ ...request, classGroupIds: ['a', 'b'] }),
    { code: 'TIMETABLE_SCOPE_NOT_FOUND' },
  )
  const school = await c.generateSchoolTimetable(request)
  assert.deepEqual(
    { ...school, classGroups: school.classGroups.map(normalize) },
    { ...r.school, classGroups: r.school.classGroups.map(normalize) },
  )
  for (const session of generated.sessions)
    assert.deepEqual(await e.lessonSessions.list({ id: session.id }), [])
  console.log(
    'PASS class and school timetable generation, unavailable weeks and preserved workload compared with TypeScript',
  )
  await e.resourceAssignments.delete({ id: r.allocation.id })
  await e.resources.delete({ id: r.room.id })
  await e.schedules.delete({ id: r.schedule.id })
  assert.deepEqual(
    lessons([await e.lessonSessions.get(existing.id)]),
    lessons([r.left]),
  )
  console.log(
    'PASS Staff schedule edits and materialization, resources, absence rules and timetable workspace against TypeScript',
  )
}
