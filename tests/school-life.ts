import assert from 'node:assert/strict'
import type { createSchoolClient } from '../../edaya_frontend/.generated/api-client/src/index'
type Client = ReturnType<typeof createSchoolClient>
export async function verifySchoolLife(
  staff: Client,
  teacher: Client,
  guardian: Client,
  studentId: string,
  expected: any,
) {
  const c = staff.commands,
    e = staff.entities,
    q = staff.queries
  const { events } = expected
  const year = { academicYearId: 'y1' }
  const [closed, level, room] = events.entries
  await assert.rejects(teacher.commands.createCalendarEvent(room), {
    status: 403,
  })
  await assert.rejects(
    c.createCalendarEvent({ ...closed, endDate: '2028-01-01' }),
    { code: 'CALENDAR_EVENT_OUT_OF_YEAR' },
  )
  await assert.rejects(c.createCalendarEvent({ ...room, endTime: '15:00' }), {
    status: 400,
  })
  await assert.rejects(c.createCalendarEvent({ ...room, scopeId: 'b' }), {
    status: 403,
  })
  for (const [i, row] of events.entries.entries()) {
    assert.deepEqual(await c.createCalendarEvent(row), events.saved[i])
  }
  const calendar = e.calendarEvents
  assert.deepEqual(
    await calendar.save({
      ...room,
      title: 'Open evening',
      location: null,
      description: 'Visit the class',
    }),
    events.changed,
  )
  const stored = events.teacher.find((row: any) => row.id === room.id)
  assert.deepEqual(await calendar.get(room.id), stored)
  assert.deepEqual(await calendar.one({ scopeKind: 'class_group' }), stored)
  assert.equal((await calendar.count(year)).count, 3)
  assert.deepEqual(await calendar.list({ ...year, $offset: 1, $limit: 1 }), [
    events.saved[0],
  ])
  assert.deepEqual(
    await teacher.entities.calendarEvents.list(year),
    events.teacher,
  )
  assert.deepEqual(
    await guardian.entities.calendarEvents.list(year),
    events.family,
  )
  const temp = [
    { ...closed, id: 'temp-1' },
    { ...level, id: 'temp-2' },
  ]
  await assert.rejects(
    calendar.batchSave({
      entities: [temp[0], { ...temp[1], scopeId: 'unknown' }],
    }),
    { status: 403 },
  )
  assert.equal((await calendar.count(year)).count, 3)
  assert.deepEqual((await calendar.batchSave({ entities: temp })).ids, [
    'temp-1',
    'temp-2',
  ])
  await assert.rejects(
    guardian.entities.calendarEvents.delete({ id: level.id }),
    { status: 403 },
  )
  await calendar.delete({ id: 'temp-1' })
  await calendar.batchDelete({ ids: ['temp-2', closed.id] })
  assert.deepEqual(await calendar.list(year), [stored, events.saved[1]])
  const adapt = (v: any) =>
    JSON.parse(
      JSON.stringify(v, (k, x) =>
        k === 'studentId' && x === 's1' ? studentId : x,
      ),
    )
  const same = (v: any, r: any) => {
    const strip = (item: any) =>
      JSON.parse(
        JSON.stringify(item, (k, x) => {
          if (k === 'updatedAt') {
            assert.ok(Number.isFinite(Date.parse(x)))
            return 'edited'
          }
          return x
        }),
      )
    assert.deepEqual(strip(v), strip(adapt(r)))
  }
  const pupil = { studentId }
  const health = e.studentHealthProfiles
  const profile = adapt(expected.profile)
  await assert.rejects(teacher.commands.upsertStudentHealthProfile(profile), {
    status: 403,
  })
  assert.deepEqual(
    await c.upsertStudentHealthProfile(profile),
    adapt(expected.health),
  )
  await assert.rejects(
    c.upsertStudentHealthProfile({ ...profile, bloodType: 'unknown' }),
    { status: 400 },
  )
  await assert.rejects(
    c.upsertStudentHealthProfile({ ...profile, studentId: 's3' }),
    { status: 403 },
  )
  assert.deepEqual(await health.get('health'), adapt(expected.health))
  assert.deepEqual(await health.one(pupil), adapt(expected.health))
  assert.equal((await health.count(pupil)).count, 1)
  const edited = await c.upsertStudentHealthProfile({
    ...pupil,
    id: 'ignored',
    allergies: null,
    updatedAt: expected.edited.updatedAt,
  })
  assert.deepEqual(edited, adapt(expected.edited))
  assert.deepEqual(await health.list(pupil), [edited])
  for (const caller of [guardian, teacher]) {
    await assert.rejects(caller.entities.studentHealthProfiles.list(pupil), {
      status: 403,
    })
    await assert.rejects(caller.entities.studentNotes.list(pupil), {
      status: 403,
    })
    await assert.rejects(
      caller.queries.getStudentNotesWithAuthors({
        ...pupil,
        includeAuthors: true,
      }),
      { status: 403 },
    )
  }
  const notes = e.studentNotes,
    entry = adapt(expected.entry)
  const note = await c.createStudentNote(entry)
  assert.deepEqual(note, adapt(expected.note))
  assert.deepEqual(await c.createStudentNote(entry), note)
  assert.equal((await notes.count(pupil)).count, 1)
  assert.deepEqual(await notes.get(note.id), note)
  assert.deepEqual(await notes.one(pupil), note)
  await assert.rejects(teacher.commands.updateStudentNote(expected.change), {
    status: 403,
  })
  same(await c.updateStudentNote(expected.change), expected.revised)
  same(await notes.list(pupil), [expected.revised])
  same(
    await q.getStudentNotesWithAuthors({ ...pupil, includeAuthors: true }),
    expected.result,
  )
  same(
    await q.getStudentNotesWithAuthors({ ...pupil, includeAuthors: false }),
    { ...expected.result, authors: [] },
  )
  console.log(
    'PASS scoped calendar, atomic event changes, confidential Staff notes, authors and health profile replacement against TypeScript',
  )
}
