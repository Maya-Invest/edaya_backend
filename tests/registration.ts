import assert from 'node:assert/strict'
import type { createSchoolClient } from '../../edaya_frontend/.generated/api-client/src/index'
import { registerAndLinkGuardian } from '../../edaya_frontend/apps/webapp/src/lib/guardians/register-and-link-guardian'
type School = ReturnType<typeof createSchoolClient>

const createdAt = '2026-01-10T00:00:00.000Z'
export const child = {
  schoolId: 'sch1',
  id: 'stu-profile',
  requestId: 'new-child',
  firstName: ' Sam ',
  lastName: 'Key',
  identifier: ' ab-１２３ ',
  gender: 'F',
  birthDate: '2014-06-11T00:00:00.000Z',
  createdAt,
}
export const edit = {
  studentId: child.id,
  firstName: 'Samira',
  nationality: ' Ivorian ',
  birthDate: null,
}
export const parent = {
  schoolId: 'sch1',
  id: 'guardian-profile',
  requestId: 'new-parent',
  firstName: ' Jo ',
  lastName: 'Key',
  phone: '00 225 (01) 23-45',
  email: 'Jo@Example.com',
  identifier: 'p-123',
  sendAccountInvitation: false,
  createdAt,
}

export async function verifyRegistration(school: School, expected: unknown) {
  const { commands, entities } = school
  const [created, retry] = await Promise.all([
    commands.registerStudent(child),
    commands.registerStudent(child),
  ])
  assert.deepEqual(created, retry)
  assert.equal(created.identifier, 'AB-123')
  await assert.rejects(
    commands.registerStudent({ ...child, lastName: 'Different' }),
    { code: 'COMMAND_REPLAY_CONFLICT' },
  )
  await assert.rejects(
    commands.registerStudent({ ...child, requestId: 'again' }),
    { code: 'STUDENT_ID_ALREADY_EXISTS' },
  )
  await assert.rejects(
    commands.registerStudent({
      ...child,
      id: 'duplicate',
      requestId: 'duplicate',
      identifier: 'ab-123',
    }),
    { code: 'IDENTIFIER_UNAVAILABLE' },
  )
  await assert.rejects(
    commands.registerStudent({ ...child, schoolId: 'eden' }),
    { status: 403 },
  )
  await assert.rejects(
    commands.updateStudentProfile({ studentId: child.id, identifier: null }),
    { code: 'IDENTIFIER_CORRECTION_REQUIRED' },
  )
  const updated = await commands.updateStudentProfile(edit)
  assert.deepEqual(await commands.registerStudent(child), updated)
  assert.deepEqual(await entities.students.get(child.id), updated)
  const directory = await school.queries.getStudentDirectory({
    q: 'samira',
    sort: 'name',
    limit: 10,
  })
  assert.deepEqual(
    directory.rows.map((s) => s.id),
    [child.id],
  )
  const status = await commands.updateStudentStatus({
    studentId: child.id,
    status: 'graduated',
  })
  await assert.rejects(
    commands.updateStudentStatus({ studentId: child.id, status: 'active' }),
    { code: 'GRADUATED_STUDENT_STATUS_RESTRICTED' },
  )
  const guardian = await commands.registerGuardian(parent)
  const profiles = {
    child: await school.queries.getStudentProfile({ studentId: child.id }),
    guardian: await school.queries.getGuardianProfile({
      guardianId: parent.id,
    }),
    missingGuardian: await school.queries.getGuardianProfile({
      guardianId: 'missing',
    }),
    directory: await school.queries.getGuardianDirectory({
      q: 'jo@example.com',
      sort: 'name',
      limit: 1,
    }),
  }
  assert.deepEqual({ created, updated, status, guardian, profiles }, expected)
  await assert.rejects(
    commands.updateGuardianProfile({
      guardianId: parent.id,
      alternativePhone: '#225012345',
    }),
    { code: 'DUPLICATE_GUARDIAN_PHONE' },
  )
  assert.deepEqual(await commands.registerGuardian(parent), guardian)
  assert.deepEqual(await commands.removeGuardian({ guardianId: parent.id }), {
    message: 'remove-guardian completed',
  })
  await assert.rejects(commands.registerGuardian(parent), {
    code: 'COMMAND_REPLAY_CONFLICT',
  })
  const generated = {
    schoolId: 'sch1',
    firstName: '',
    lastName: 'Key',
    requestId: 'guardian-server-id',
  }
  const first = await commands.registerGuardian(generated)
  assert.match(first.id, /^[0-9a-f-]{36}$/)
  assert.deepEqual(await commands.registerGuardian(generated), first)
  const family = {
    guardianId: 'family',
    linkId: 'family-link',
    studentId: 'stu1',
    schoolId: 'sch1',
    firstName: 'Jo',
    lastName: 'Key',
    phone: parent.phone,
    email: parent.email,
    createdAt,
  }
  await registerAndLinkGuardian(school, family)
  await registerAndLinkGuardian(school, family)
  const contacts = await school.queries.getStudentContacts({
    studentId: family.studentId,
  })
  assert.equal(contacts.guardians[0].id, family.guardianId)
  assert.equal(contacts.links[0].id, family.linkId)
  for (const sort of ['relation', 'students', 'phone', 'roster'] as const) {
    const directory = await school.queries.getGuardianDirectory({
      q: '225012345',
      sort,
      sortDir: 'desc',
    })
    assert.deepEqual(directory.guardiansRaw, contacts.guardians)
    assert.deepEqual(directory.linksRaw, contacts.links)
    assert.deepEqual(directory.studentsRaw, [
      await entities.students.get(family.studentId),
    ])
    assert.deepEqual(directory.enrollmentsRaw.map((r) => r.id).sort(), [
      'e1',
      'e2',
    ])
    assert.equal(directory.total, 1)
  }
  assert.deepEqual(
    await school.queries.getGuardianProfile({ guardianId: parent.id }),
    { guardian: null, links: [] },
  )
  assert.deepEqual(
    await school.queries.getStudentProfile({ studentId: 'no-such-child' }),
    { profile: null },
  )
  assert.deepEqual(
    await entities.guardianLinks.count({ guardianId: family.guardianId }),
    { count: 1 },
  )
  await assert.rejects(
    commands.removeGuardian({ guardianId: family.guardianId }),
    { code: 'GUARDIAN_HAS_DEPENDENCIES' },
  )
  console.log(
    'PASS Staff registration, current-profile replay, identifier protection, edits, graduation, linked guardian and removal',
  )
}
