import assert from 'node:assert/strict'
import type { createSchoolClient } from '../../edaya_frontend/.generated/api-client/src/index'
type Client = ReturnType<typeof createSchoolClient>

export const teacherInput = {
  schoolId: 'sch1',
  id: 't-alex',
  requestId: 'teacher-1',
  identifier: 'teach-001',
  firstName: ' Alex ',
  lastName: 'Cole',
  email: 'teacher@example.com',
  phone: null,
  createdAt: '2026-01-01T00:00:00.000Z',
}
export const homeroom = {
  id: 'home',
  teacherId: 't-alex',
  academicYearId: 'ay1',
  kind: 'homeroom' as const,
  classGroupId: 'cg1',
}
export const teacherChange = {
  teacherId: 't-alex',
  email: null,
  phone: '12345',
}

export async function verifyTeachers(client: Client, expected: any) {
  const { queries, commands } = client
  const registered = await commands.registerTeacher(teacherInput)
  assert.deepEqual(registered, expected.registered)
  assert.deepEqual(await commands.registerTeacher(teacherInput), registered)
  const updated = await commands.updateTeacherProfile(teacherChange)
  assert.deepEqual(updated, expected.updated)
  assert.deepEqual(await commands.registerTeacher(teacherInput), updated)
  await assert.rejects(
    commands.updateTeacherProfile({ ...teacherChange, identifier: 'new' }),
    { code: 'IDENTIFIER_CORRECTION_REQUIRED' },
  )
  await assert.rejects(
    commands.assignTeacher({ ...homeroom, classGroupId: 'cg2' }),
    { code: 'CLASS_GROUP_NOT_FOUND' },
  )
  const assigned = await commands.assignTeacher(homeroom)
  const page = await queries.getTeacherDirectory({
    sort: 'assignments',
    status: 'active',
    q: 'teach-001',
  })
  assert.deepEqual(page, expected.page)
  for (const row of [assigned, expected.assignment]) {
    assert.equal(new Date(row.createdAt).toISOString(), row.createdAt)
  }
  assert.deepEqual(
    { ...assigned, createdAt: null },
    { ...expected.assignment, createdAt: null },
  )
  const changed = await commands.assignTeacher({
    ...homeroom,
    responsibility: 'mentor',
  })
  assert.equal(changed.createdAt, assigned.createdAt)
  assert.equal(changed.responsibility, 'mentor')
  assert.ok(changed.updatedAt)
  const teacherId = teacherInput.id
  await assert.rejects(commands.removeTeacher({ teacherId }), {
    code: 'TEACHER_HAS_DEPENDENCIES',
  })
  assert.deepEqual(
    await commands.removeTeacherAssignment({
      teacherAssignmentId: assigned.id,
    }),
    { message: 'remove-teacher-assignment completed' },
  )
  assert.equal(
    (await commands.updateTeacherStatus({ teacherId, isActive: false }))
      .isActive,
    false,
  )
  assert.equal(
    (await queries.getTeacherDirectory({ status: 'inactive', q: '12345' }))
      .total,
    1,
  )
  assert.equal(
    (await queries.getTeacherDirectory({ status: 'active', q: '12345' })).total,
    0,
  )
  assert.deepEqual(await commands.removeTeacher({ teacherId }), {
    message: 'remove-teacher completed',
  })
  await assert.rejects(commands.registerTeacher(teacherInput), {
    code: 'COMMAND_REPLAY_CONFLICT',
  })
  console.log(
    'PASS Staff teacher registration, profile, assignment, directory and dependency checks',
  )
}

export async function verifyTeacherAccess(
  staff: Client,
  teacher: Client,
  nextStaff: Client,
  nextTeacher: Client,
  expected: any,
) {
  const teacherId = 'teacher-id'
  const selected = { academicYearId: 'y1' }
  await assert.rejects(
    teacher.commands.updateTeacherStatus({ teacherId, isActive: false }),
    { status: 403 },
  )
  const lookup = () => teacher.queries.getTeacherAssignmentCatalog(selected)
  const original = await lookup()
  assert.equal(original.classes.length, 1)
  await staff.commands.updateTeacherStatus({ teacherId, isActive: false })
  await assert.rejects(lookup(), { status: 403 })
  await staff.commands.updateTeacherStatus({ teacherId, isActive: true })
  assert.deepEqual(await lookup(), original)
  const page = await staff.queries.getTeacherDirectory({ sort: 'assignments' })
  assert.deepEqual(page.assignmentCounts, { [teacherId]: 3 })
  const call = () =>
    teacher.queries.getAttendanceCall({
      occurrence: { kind: 'daily', classGroupId: 'a', date: '2026-09-09' },
    })
  assert.equal((await call()).submitted, false)
  await staff.commands.removeTeacherAssignment({
    teacherAssignmentId: 'home-a',
  })
  await assert.rejects(call(), { status: 403 })
  assert.equal(
    (
      await teacher.queries.getTeacherClassRoster({
        ...selected,
        classGroupId: 'a',
      })
    ).attendanceMode,
    'daily',
  )
  const subjectOnly = await teacher.authorization.effectiveGrants()
  assert.deepEqual(
    subjectOnly.grants.find((g) => g.permission === 'ATTENDANCE_RECORD')
      ?.scopes,
    [
      {
        kind: 'subject',
        subjectId: 'literature',
        classGroupId: 'a',
        gradeLevelId: 'g0',
      },
    ],
  )
  await staff.commands.assignTeacher({
    ...homeroom,
    id: 'home-a',
    teacherId,
    ...selected,
    classGroupId: 'a',
  })
  assert.equal((await call()).submitted, false)

  const next = { academicYearId: 'y2', classGroupId: 'b' }
  const roster = () => nextTeacher.queries.getTeacherClassRoster(next)
  await assert.rejects(roster(), { status: 403 })
  await nextStaff.commands.assignTeacher({
    ...homeroom,
    ...next,
    id: 'home-b',
    teacherId,
  })
  assert.deepEqual((await roster()).students, [])
  const snapshot = await nextTeacher.authorization.effectiveGrants()
  assert.deepEqual(
    snapshot.grants,
    expected.map((grant: any) => ({
      ...grant,
      academicYearId: 'y2',
      scopes: grant.scopes.map((scope: any) => ({
        ...scope,
        classGroupId: 'b',
      })),
    })),
  )
  await assert.rejects(teacher.queries.getTeacherClassRoster(next), {
    status: 403,
  })
  await nextStaff.commands.removeTeacherAssignment({
    teacherAssignmentId: 'home-b',
  })
  await assert.rejects(roster(), { status: 403 })
  assert.deepEqual(
    (await nextTeacher.authorization.effectiveGrants()).grants,
    [],
  )
  console.log(
    'PASS live Teacher grants, deactivation, homeroom and subject attendance, new year assignment and removal',
  )
}
