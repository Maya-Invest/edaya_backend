import assert from 'node:assert/strict'
import type { createSchoolClient } from '../../edaya_frontend/.generated/api-client/src/index'
type Client = ReturnType<typeof createSchoolClient>
export const employee = {
  schoolId: 'sch1',
  id: 'member-2',
  requestId: 'staff-2',
  firstName: ' Sam ',
  lastName: 'Lane',
  identifier: 'sta-010',
  email: 'sam@example.com',
  sendAccountInvitation: false,
  createdAt: '2026-01-01T00:00:00.000Z',
}
export const staffChange = {
  staffId: employee.id,
  phone: ' 123 ',
  profileRole: ' Librarian ',
  email: null,
}
export const responsibility = {
  id: 'library-1',
  staffId: employee.id,
  responsibility: 'Library',
  academicYearId: 'ay1',
  classGroupId: 'cg1',
  permissions: ['CLASS_READ', 'CLASS_READ'] as ['CLASS_READ', 'CLASS_READ'],
  createdAt: employee.createdAt,
}
export const memberQuery = { schoolId: employee.schoolId, staffId: employee.id }
export const staffQuery = { q: 'Sam Lane', sort: 'role' as const }
export async function verifyStaffManagement(
  client: Client,
  local: Client,
  expected: any,
) {
  const { entities, queries, commands } = client
  const { staffId } = memberQuery
  const member = await commands.registerStaffMember(employee)
  assert.deepEqual(member, expected.member)
  assert.deepEqual(await commands.registerStaffMember(employee), member)
  await assert.rejects(
    commands.registerStaffMember({
      ...employee,
      id: 'another',
      requestId: 'other-id',
    }),
    { code: 'IDENTIFIER_UNAVAILABLE' },
  )
  assert.deepEqual(
    await commands.updateStaffMemberProfile(staffChange),
    expected.edited,
  )
  assert.deepEqual(
    await commands.registerStaffMember(employee),
    expected.edited,
  )
  await assert.rejects(
    commands.updateStaffMemberProfile({ staffId, identifier: 'NEW' }),
    { code: 'IDENTIFIER_CORRECTION_REQUIRED' },
  )
  const employeeQuery = { accountKind: 'human' as const, id: staffId }
  assert.deepEqual(await entities.staffMembers.list(employeeQuery), [
    expected.edited,
  ])
  assert.deepEqual(
    await entities.staffMembers.one(employeeQuery),
    expected.edited,
  )
  assert.equal((await entities.staffMembers.count(employeeQuery)).count, 1)
  const assignment = await commands.assignStaffToClass(responsibility)
  assert.deepEqual(assignment, expected.assignment)
  assert.deepEqual(await queries.getStaffDirectory(staffQuery), expected.page)
  const profile = await queries.getStaffProfile(memberQuery)
  const fixed = (result: any) => {
    const group = result.profile.groups[0]
    assert.equal(new Date(group.createdAt).toISOString(), group.createdAt)
    return {
      ...result,
      profile: {
        ...result.profile,
        groups: [
          { ...group, createdAt: null },
          ...result.profile.groups.slice(1),
        ],
      },
    }
  }
  assert.deepEqual(fixed(profile), fixed(expected.profile))
  assert.deepEqual(
    await queries.getStaffProfile({ ...memberQuery, staffId: 'missing' }),
    expected.missing,
  )
  await assert.rejects(
    queries.getStaffProfile({ ...memberQuery, schoolId: 'eden' }),
    { status: 403 },
  )
  await assert.rejects(
    commands.assignStaff({ ...responsibility, classGroupId: 'cg2' }),
    { code: 'STAFF_ASSIGNMENT_PLACEMENT_MISMATCH' },
  )
  await assert.rejects(
    commands.assignStaff({ ...responsibility, permissions: ['STAFF_MANAGE'] }),
    { code: 'STAFF_ASSIGNMENT_SCOPE_MISMATCH' },
  )
  assert.deepEqual(
    await entities.staffAssignments.get(assignment.id),
    assignment,
  )
  const modified = await commands.assignStaff({
    ...responsibility,
    responsibility: 'Reading',
  })
  assert.equal(modified.responsibility, 'Reading')
  assert.deepEqual(await entities.staffAssignments.list({ staffId }), [
    modified,
  ])
  assert.deepEqual(await entities.staffAssignments.one({ staffId }), modified)
  assert.equal((await entities.staffAssignments.count({ staffId })).count, 1)
  await assert.rejects(commands.removeStaffMember({ staffId }), {
    code: 'STAFF_MEMBER_HAS_DEPENDENCIES',
  })
  assert.deepEqual(
    await commands.removeStaffAssignment({ staffAssignmentId: assignment.id }),
    { message: 'remove-staff-assignment completed' },
  )
  assert.equal(
    (await commands.updateStaffMemberStatus({ staffId, isActive: false }))
      .isActive,
    false,
  )
  assert.equal(
    (await entities.staffMembers.count({ isActive: false })).count,
    1,
  )
  await assert.rejects(
    commands.updateStaffMemberStatus({ staffId: 'user1', isActive: false }),
    { status: 403 },
  )
  assert.deepEqual(await commands.removeStaffMember({ staffId }), {
    message: 'remove-staff-member completed',
  })
  await assert.rejects(commands.registerStaffMember(employee), {
    code: 'COMMAND_REPLAY_CONFLICT',
  })

  const target = {
    staffId: 'staff-id',
    academicYearId: 'y1',
    responsibility: 'Monitoring',
    createdAt: employee.createdAt,
  }
  const subject = await local.commands.assignStaffToClassSubject({
    ...target,
    id: 'subj-monitor',
    classSubjectId: 'literature-a',
    permissions: ['ACADEMIC_PROGRAM_READ'],
  })
  const lesson = await local.commands.assignStaffToLessonSession({
    ...target,
    id: 'lesson-monitor',
    lessonSessionId: 'lesson-1',
    permissions: ['ATTENDANCE_RECORD'],
  })
  const grants = (await local.authorization.effectiveGrants()).grants.filter(
    (g) => g.source === 'assignment',
  )
  assert.deepEqual(grants.map((g) => g.scopes[0].kind).sort(), [
    'lesson_session',
    'subject',
  ])
  const page = await local.queries.getStaffDirectory({
    sort: 'classes',
    limit: 1,
  })
  assert.equal(page.assignments.length, 2)
  assert.deepEqual(
    page.subjects.map((s) => s.name),
    ['Literature'],
  )
  assert.deepEqual(
    page.classSubjects.map((o) => o.id),
    ['literature-a'],
  )
  await assert.rejects(
    local.commands.assignStaff({
      ...target,
      id: 'invalid',
      classGroupId: 'a',
      permissions: ['PAYMENT_RECORD'],
    }),
    { status: 403 },
  )
  for (const row of [subject, lesson]) {
    await local.commands.removeStaffAssignment({ staffAssignmentId: row.id })
  }
  assert.deepEqual(
    (await local.authorization.effectiveGrants()).grants.filter(
      (g) => g.source === 'assignment',
    ),
    [],
  )
  console.log(
    'PASS Staff directory, profiles, registration, assignment scopes, delegation and removal',
  )
}
