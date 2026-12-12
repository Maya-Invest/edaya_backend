import assert from 'node:assert/strict'
import type { createSchoolClient } from '../../edaya_frontend/.generated/api-client/src/index'

export async function verifyStaffStartup(
  staff: ReturnType<typeof createSchoolClient>,
) {
  const selection = { schoolId: 'eden' }
  const { entities, queries } = staff
  const profile = await entities.staffMembers.get('staff-id')
  assert.equal(profile.schoolId, 'eden')
  assert.equal(profile.accountKind, 'human')
  const onboarding = await staff.onboarding.accountStatus()
  assert.deepEqual(onboarding, {
    wizardCompleted: true,
    maxReachedStep: 4,
    schoolStepSubmitted: true,
    structureStepSubmitted: true,
  })
  const context = await queries.getAcademicContext(selection)
  const years = await entities.academicYears.list(selection)
  const periods = await entities.academicPeriods.list(selection)
  assert.deepEqual(context, {
    school: await entities.schools.get('eden'),
    years,
    periods,
  })
  const supplement = await queries.getStaffShellSupplement(selection)
  const classes = await entities.classGroups.list(selection)
  const grades = await entities.gradeLevels.list(selection)
  const definitions = await entities.periodDefinitions.list(selection)
  const counts = await queries.getAppShellCounts({
    ...selection,
    classGroupIds: classes.map((c) => c.id),
  })
  assert.deepEqual(supplement, { classes, grades, definitions, counts })
  assert.deepEqual(counts, {
    ...selection,
    activeEnrollmentCountsByClass: { a: 1, b: 0, c: 0 },
    studentCount: 3,
    guardianCount: 1,
    staffCount: 1,
    teacherCount: 1,
  })
  assert.equal(periods[0].name, 'Term 1')
  assert.equal(definitions[0].startTime, '08:00')
  assert.equal(grades.length, 3)
  assert.equal(classes.length, 3)
  for (const [resource, row] of [
    [entities.classGroups, classes[0]],
    [entities.gradeLevels, grades[0]],
    [entities.academicPeriods, periods[0]],
    [entities.periodDefinitions, definitions[0]],
  ] as const) {
    assert.deepEqual(await resource.get(row.id), row)
    assert.deepEqual(await resource.one({ id: row.id }), row)
    assert.deepEqual(await resource.count({ id: row.id }), { count: 1 })
  }
  await assert.rejects(queries.getAcademicContext({ schoolId: 'other' }), {
    status: 403,
  })
  await assert.rejects(queries.getStaffShellSupplement({ schoolId: 'other' }), {
    status: 403,
  })
  await assert.rejects(
    queries.getAppShellCounts({ ...selection, classGroupIds: ['unknown'] }),
    { status: 403 },
  )
  console.log(
    'PASS Staff profile, onboarding, academic context, grades, classes, counts and combined shell parity',
  )
}
