import assert from 'node:assert/strict'
import type { createSchoolClient } from '../../edaya_frontend/.generated/api-client/src/index'
type Client = ReturnType<typeof createSchoolClient>
function compare(actual: any, expected: any, generated = false) {
  const normalized = (row: any) => {
    assert.ok(Number.isFinite(Date.parse(row.createdAt)))
    assert.ok(Date.parse(row.updatedAt) >= Date.parse(row.createdAt) - 10)
    if (generated) assert.match(row.id, /^[\da-f-]{36}$/)
    return {
      ...row,
      createdAt: 'instant',
      updatedAt: 'instant',
      id: generated ? 'generated' : row.id,
    }
  }
  assert.deepEqual(normalized(actual), normalized(expected))
}
async function read(set: any, row: any) {
  const filter = { id: row.id }
  assert.deepEqual(await set.get(row.id), row)
  assert.deepEqual(await set.list(filter), [row])
  assert.deepEqual(await set.one(filter), row)
  assert.deepEqual(await set.count(filter), { count: 1 })
}
export async function verifyIntake(
  staff: Client,
  teacher: Client,
  guardian: Client,
  studentId: string,
  reference: any,
) {
  const r = JSON.parse(
    JSON.stringify(reference).replaceAll('"s1"', JSON.stringify(studentId)),
  )
  const c = staff.commands,
    e = staff.entities
  const collections = [
    [
      e.academicDisciplines,
      (v: any) => c.configureAcademicDiscipline(v),
      r.discipline,
    ],
    [e.placementStatuses, (v: any) => c.configurePlacementStatus(v), r.status],
    [e.staffRoles, (v: any) => c.configureStaffRole(v), r.role],
  ] as const
  await assert.rejects(teacher.commands.configureStaffRole(r.role), {
    status: 403,
  })
  for (const [i, [set, configure, input]] of collections.entries()) {
    const row = await configure(input)
    compare(row, r.created[i])
    await read(set, row)
    await configure({ ...input, id: input.id + '-second' })
  }
  const pupil = await c.upsertStudentAcademicYearProfile(r.student)
  const member = await c.upsertTeacherAcademicYearProfile(r.teacher)
  compare(pupil, r.pupil, true)
  compare(member, r.member, true)
  await read(e.studentAcademicYearProfiles, pupil)
  await read(e.teacherAcademicYearProfiles, member)
  await assert.rejects(
    guardian.entities.studentAcademicYearProfiles.get(pupil.id),
    { status: 403 },
  )
  await assert.rejects(
    teacher.commands.removeTeacherAcademicYearProfile({ id: member.id }),
    { status: 403 },
  )
  await assert.rejects(e.academicDisciplines.delete({ id: r.discipline.id }), {
    code: 'DISCIPLINE_IN_USE',
  })
  await assert.rejects(
    e.placementStatuses.batchDelete({
      ids: [r.status.id + '-second', r.status.id],
    }),
    { code: 'PLACEMENT_STATUS_IN_USE' },
  )
  assert.equal(
    (await e.placementStatuses.get(r.status.id + '-second')).name,
    r.status.name,
  )
  compare(
    await c.configurePlacementStatus({
      ...r.status,
      name: 'Old grant',
      isActive: false,
    }),
    r.disabled,
  )
  await assert.rejects(
    c.upsertStudentAcademicYearProfile({ ...r.student, studentId: 's3' }),
    { code: 'PLACEMENT_STATUS_INACTIVE' },
  )
  const updated = await c.upsertStudentAcademicYearProfile({
    ...r.student,
    isRepeating: null,
  })
  compare(updated, r.updated, true)
  assert.equal(updated.id, pupil.id)
  assert.equal(updated.createdAt, pupil.createdAt)
  const changed = await c.upsertTeacherAcademicYearProfile({
    teacherId: member.teacherId,
    academicYearId: 'y1',
    hoursPeriod: 'week',
    hoursPeriodLabel: null,
  })
  compare(changed, r.changed, true)
  assert.equal(changed.id, member.id)
  assert.equal(changed.createdAt, member.createdAt)
  assert.deepEqual(
    await c.removeTeacherAcademicYearProfile({ id: member.id }),
    { id: member.id },
  )
  assert.deepEqual(await c.removeStudentAcademicYearProfile({ id: pupil.id }), {
    id: pupil.id,
  })
  assert.deepEqual(await e.studentAcademicYearProfiles.list({ studentId }), [])
  assert.deepEqual(
    await e.teacherAcademicYearProfiles.list({ teacherId: member.teacherId }),
    [],
  )
  for (const [set, , input] of collections) {
    await set.delete({ id: input.id })
    await set.batchDelete({ ids: [input.id + '-second'] })
    assert.deepEqual(await set.list({ id: input.id }), [])
  }
  await assert.rejects(guardian.commands.correctHumanIdentifier(r.fix), {
    status: 403,
  })
  assert.deepEqual(await c.correctHumanIdentifier(r.fix), r.corrected)
  assert.deepEqual(await c.correctHumanIdentifier(r.fix), r.corrected)
  await assert.rejects(
    c.correctHumanIdentifier({ ...r.fix, requestId: 'stale' }),
    { code: 'IDENTIFIER_REVIEW_STALE' },
  )
  assert.equal(
    (await e.students.get(studentId)).identifier,
    r.corrected.identifier,
  )
  assert.deepEqual(
    await c.correctHumanIdentifier({
      ...r.fix,
      expectedIdentifier: r.corrected.identifier,
      identifier: null,
      requestId: 'clear',
    }),
    { id: studentId, identifier: null },
  )
  const before = await e.schools.get('eden')
  await assert.rejects(teacher.commands.updateSchoolConfiguration(r.update), {
    status: 403,
  })
  await assert.rejects(
    c.updateSchoolConfiguration({ ...r.update, ownerSubjectId: null }),
    { code: 'SCHOOL_OWNER_COMMAND_REQUIRED' },
  )
  await assert.rejects(
    c.updateSchoolConfiguration({ ...r.update, financeCurrency: 'EUR' }),
    { code: 'SCHOOL_CURRENCY_LOCKED' },
  )
  const school = await c.updateSchoolConfiguration(r.update)
  const same = { ...r.school }
  for (const key of [
    'createdAt',
    'ownerSubjectId',
    'issuanceAssetVersion',
    'logoAttachmentId',
    'crestAttachmentId',
    'signatureAttachmentId',
    'stampAttachmentId',
    'publicBrandingPurposes',
  ]) {
    if (Object.hasOwn(before, key)) same[key] = (before as any)[key]
  }
  assert.deepEqual(school, same)
  assert.deepEqual(await e.schools.get('eden'), school)
}
