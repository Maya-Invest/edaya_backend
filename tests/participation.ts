import assert from 'node:assert/strict'
import type { createSchoolClient } from '../../edaya_frontend/.generated/api-client/src/index'
type Client = ReturnType<typeof createSchoolClient>
export async function participationChecks(
  staff: Client,
  teacher: Client,
  family: Client,
  placement: { id: string; studentId: string },
  expected: any,
) {
  const { studentId, id: studentClassEnrollmentId } = placement
  const academicYearId = 'y1',
    classSubjectId = 'literature-a'
  const q = { studentId, academicYearId }
  const child = { ...q, classSubjectId, view: 'logbook' as const }
  await assert.rejects(family.queries.getGuardianCurriculum(child), {
    status: 403,
  })
  const commands = staff.commands
  const operations = [
    {
      studentClassEnrollmentId,
      classSubjectId,
      selection: { scope: 'annual' as const },
    },
  ]
  const cmd = {
    requestId: 'annual',
    expectedRevisions: { [classSubjectId]: 0 },
    operations,
  }
  await assert.rejects(teacher.commands.manageStudentSubjectEnrollments(cmd), {
    status: 403,
  })
  await assert.rejects(
    commands.manageStudentSubjectEnrollments({
      ...cmd,
      operations: [...operations, ...operations],
    }),
    { code: 'DUPLICATE_SUBJECT_ENROLLMENT_OPERATION' },
  )
  const saved = await commands.manageStudentSubjectEnrollments(cmd)
  assert.deepEqual(saved.revisions, expected.saved.revisions)
  assert.deepEqual(await commands.manageStudentSubjectEnrollments(cmd), saved)
  await assert.rejects(
    commands.manageStudentSubjectEnrollments({ ...cmd, requestId: 'stale' }),
    { code: 'SUBJECT_PARTICIPATION_REVISION_CONFLICT' },
  )
  const subjects = await staff.queries.getStudentSubjectEnrollments(q)
  const normalize = (value: any) =>
    JSON.parse(
      JSON.stringify(value, (k, v) => {
        if (
          k === 'createdAt' ||
          k === 'updatedAt' ||
          (k === 'enrolledAt' && v !== '2026-09-01T00:00:00.000Z')
        )
          return 'time'
        if (k === 'progress')
          return [...v].sort((a, b) =>
            a.classSubjectMatterId.localeCompare(b.classSubjectMatterId),
          )
        if ([studentId, 's1'].includes(v)) return 'student'
        if ([studentClassEnrollmentId, 'e-s1'].includes(v)) return 'placement'
        if (
          [saved.enrollmentIds[0], expected.saved.enrollmentIds[0]].includes(v)
        )
          return 'selected'
        if (k === 'firstName' && ['Ben', 'Ann'].includes(v)) return 'first'
        return v
      }),
    )
  assert.deepEqual(normalize(subjects), normalize(expected.subjects))
  assert.deepEqual(
    normalize(
      await staff.queries.getClassSubjectRoster({
        classSubjectId,
        at: '2027-01-16T00:00:00.000Z',
      }),
    ),
    normalize(expected.roster),
  )
  assert.deepEqual(
    normalize(await family.queries.getGuardianCurriculum(child)),
    normalize(expected.curriculum),
  )
  const records = staff.entities.subjectEnrollments
  const id = saved.enrollmentIds[0]
  assert.equal(subjects.enrollments.length, 1)
  assert.equal(subjects.enrollments[0].id, id)
  assert.deepEqual(await records.get(id), subjects.enrollments[0])
  assert.deepEqual(
    await records.list({ studentClassEnrollmentId }),
    subjects.enrollments,
  )
  assert.deepEqual(
    await records.one({ classSubjectId }),
    subjects.enrollments[0],
  )
  assert.equal((await records.count({ id })).count, 1)
  assert.equal(
    (
      await staff.queries.getClassSubjectRoster({
        classSubjectId,
        at: '2026-09-01T00:00:00.000Z',
      })
    ).basis,
    'unavailable',
  )
  const occurrence = { kind: 'lesson' as const, lessonSessionId: 'workshop' }
  const call = await teacher.queries.getAttendanceCall({ occurrence })
  assert.equal(call.version, 1)
  assert.equal(call.students[0].id, studentId)
  console.log(
    'PASS optional subject enrollment, version invalidation, family participation and current roster against TypeScript',
  )
  return async () => {
    const withdraw = {
      ...cmd,
      requestId: 'remove',
      expectedRevisions: { [classSubjectId]: 1 },
      operations: [{ ...operations[0], selection: { scope: 'none' as const } }],
    }
    const result = await commands.manageStudentSubjectEnrollments(withdraw)
    assert.equal(result.revisions[classSubjectId], 2)
    assert.deepEqual(
      await commands.manageStudentSubjectEnrollments(withdraw),
      result,
    )
    assert.equal((await records.count({ id })).count, 0)
    assert.equal(
      (await teacher.queries.getAttendanceCall({ occurrence })).version,
      2,
    )
    const resumed = await commands.manageStudentSubjectEnrollments({
      ...cmd,
      requestId: 'return',
      expectedRevisions: { [classSubjectId]: 2 },
    })
    assert.equal(resumed.revisions[classSubjectId], 3)
  }
}
