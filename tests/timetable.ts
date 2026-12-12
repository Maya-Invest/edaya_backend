import assert from 'node:assert/strict'
import type { createSchoolClient } from '../../edaya_frontend/.generated/api-client/src/index'
type Client = ReturnType<typeof createSchoolClient>
const dates = { startDate: '2026-11-10', endDate: '2026-11-11' }
const teacher = { teacherId: 'teacher-id', ...dates }
const history = { ...teacher, academicYearId: 'y1' }
const group = { classGroupId: 'a', ...dates }
const id = { lessonSessionId: 'lesson-1' }
export async function verifyCalendar(
  staff: Client,
  own: Client,
  expected: any,
) {
  const { queries, entities } = own
  assert.deepEqual(
    await queries.getTeacherTimetable(teacher),
    expected.timetable,
  )
  assert.deepEqual(
    await queries.getTeacherSessionHistory(history),
    expected.history,
  )
  assert.deepEqual(
    await staff.queries.getClassGroupTimetable(group),
    expected.group,
  )
  assert.deepEqual(await queries.getClassGroupTimetable(group), expected.group)
  await assert.rejects(
    queries.getTeacherTimetable({ ...teacher, teacherId: 'unrelated' }),
    { status: 403 },
  )
  await assert.rejects(
    queries.getClassGroupTimetable({ ...group, classGroupId: 'b' }),
    { status: 403 },
  )
  await assert.rejects(
    queries.getTeacherSessionHistory({ ...history, startDate: '2026-10-01' }),
    { code: 'INVALID_HISTORY_RANGE' },
  )
  const filtered = await queries.getTeacherSessionHistory({
    ...history,
    classSubjectId: 'unrelated',
  })
  assert.deepEqual(filtered.entries, [])
  const lesson = await entities.lessonSessions.get(id.lessonSessionId)
  const filter = {
    classGroupId: 'a',
    startsAt: {
      $gte: '2026-11-10T00:00:00.000Z',
      $lt: '2026-11-11T00:00:00.000Z',
    },
  }
  assert.deepEqual(await entities.lessonSessions.one(filter), lesson)
  assert.deepEqual(await entities.lessonSessions.list(filter), [lesson])
  assert.equal((await entities.lessonSessions.count(filter)).count, 1)
  await assert.rejects(own.commands.cancelLessonSession(id), { status: 403 })
  console.log(
    'PASS matching Teacher history and timetable, Staff class timetable and lesson reads',
  )
}
export async function verifyChanges(staff: Client, own: Client, expected: any) {
  const { commands } = staff
  const edited = await commands.updateLessonSession({
    ...id,
    displayLabel: 'Workshop 2',
  })
  assert.deepEqual(edited, expected.edit)
  const move = {
    ...id,
    startsAt: '2026-11-11T09:00:00Z',
    endsAt: '2026-11-11T10:00:00Z',
  }
  const moved = await commands.rescheduleOccurrence(move)
  assert.deepEqual(moved, expected.moved)
  const prior = { ...teacher, endDate: '2026-11-10' }
  assert.deepEqual((await own.queries.getTeacherTimetable(prior)).events, [])
  assert.equal(
    (await own.queries.getTeacherTimetable(teacher)).events[0].title,
    'Workshop 2',
  )
  const call = await own.queries.getAttendanceCall({
    occurrence: { kind: 'lesson', ...id },
  })
  assert.equal(call.version, 1)
  for (let i = 0; i < 2; i++)
    assert.deepEqual(await commands.cancelLessonSession(id), expected.cancelled)
  assert.deepEqual(
    (await own.queries.getTeacherSessionHistory(history)).entries,
    [],
  )
  await assert.rejects(commands.rescheduleOccurrence(move), {
    code: 'OCCURRENCE_IMMUTABLE',
  })
  console.log(
    'PASS Staff edits, rescheduling, attendance version and repeated cancellation against TypeScript',
  )
}
