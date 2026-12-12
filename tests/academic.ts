import assert from 'node:assert/strict'
import type { createSchoolClient } from '../../edaya_frontend/.generated/api-client/src/index'
import type { academicReference } from './academic-reference'
import { schoolSetup } from './school-setup'
type Client = ReturnType<typeof createSchoolClient>
export const yearDraft = {
  id: 'year-one',
  name: 'Année 2026',
  startDate: '2026-01-01',
  endDate: '2026-12-31',
}
export const periodDraft = {
  id: 'term-one',
  academicYearId: yearDraft.id,
  name: 'Printemps',
  startDate: '2026-01-01',
  endDate: '2026-05-31',
  type: 'semester' as const,
}
export const slotDraft = {
  id: 'slot',
  academicYearId: yearDraft.id,
  name: 'Morning',
  dayOfWeek: 'monday' as const,
  order: 1,
  startTime: '08:00',
  endTime: '09:00',
}
export async function verifyAcademic(
  client: (h: Record<string, string>) => Client,
  creationInvitationId: string,
  reference: Awaited<ReturnType<typeof academicReference>>,
) {
  const account = client({
    'X-School-Id': '',
    'X-Actor-Id': '',
    'X-Actor-Kind': '',
  })
  const school = await account.onboarding.registerSchool({
    name: 'Calendar',
    creationInvitationId,
    timeZone: 'Africa/Abidjan',
    ownerFirstName: 'Emilie',
    ownerLastName: 'Test',
  })
  const schoolId = school.id
  const { actorId } = (await account.authorization.profiles()).profiles.find(
    (row) => row.schoolId === schoolId,
  )!
  const selected = client({
    'X-School-Id': schoolId,
    'X-Actor-Id': actorId,
    'X-Actor-Kind': 'staff',
  })
  const { entities, commands, onboarding } = selected
  assert.equal((await onboarding.accountStatus()).maxReachedStep, 1)
  const {
    academicYears: years,
    academicPeriods: periods,
    periodDefinitions: slots,
  } = entities
  const year = await commands.createAcademicYear({ ...yearDraft, schoolId })
  const period = await commands.createAcademicPeriod({
    ...periodDraft,
    schoolId,
  })
  const slot = await commands.configurePeriodDefinition(slotDraft)
  function compare(row: unknown, expected: unknown) {
    const stable = ({ createdAt, schoolId, ...fields }: any) => fields
    assert.deepEqual(stable(row), stable(expected))
  }
  compare(year, reference.year)
  compare(period, reference.period)
  compare(slot, reference.slot)
  assert.equal((await onboarding.accountStatus()).maxReachedStep, 2)
  await assert.rejects(
    commands.createAcademicPeriod({
      ...periodDraft,
      id: 'other',
      schoolId,
      startDate: '2026-05-31T12:00:00Z',
      endDate: '2026-07-10',
    }),
    { code: reference.overlap },
  )
  await assert.rejects(years.save({ ...year, endDate: '2026-04-30' }), {
    code: 'ACADEMIC_YEAR_EXCLUDES_PERIODS',
  })
  const edited = await years.save({ ...year, name: 'Année scolaire 2026' })
  assert.equal(edited.name, 'Année scolaire 2026')
  assert.equal(
    (await periods.save({ ...period, name: 'Semestre 1' })).name,
    'Semestre 1',
  )
  assert.equal((await slots.save({ ...slot, name: 'P1' })).name, 'P1')
  await assert.rejects(years.delete({ id: year.id }), {
    code: 'ACADEMIC_YEAR_HAS_DEPENDENCIES',
  })
  const temp = {
    ...year,
    id: 'temp',
    name: 'Extra',
    startDate: '2029-01-01',
    endDate: '2029-12-31',
  }
  const batch = { ...temp, id: 'batch' }
  assert.deepEqual(await years.batchSave({ entities: [temp, batch] }), {
    ids: ['temp', 'batch'],
  })
  assert.equal(
    (await years.batchDelete({ ids: ['batch'] })).message,
    'academicYears batch deleted',
  )
  const extras = [
    {
      ...period,
      id: 'p2',
      academicYearId: temp.id,
      startDate: '2029-01-01',
      endDate: '2029-05-01',
    },
    {
      ...period,
      id: 'p3',
      academicYearId: temp.id,
      startDate: '2029-05-02',
      endDate: '2029-09-01',
    },
  ]
  await assert.rejects(
    periods.batchSave({
      entities: [extras[0], { ...extras[1], startDate: '2029-05-01' }],
    }),
    { code: 'ACADEMIC_PERIOD_OVERLAP' },
  )
  assert.equal((await periods.count({ academicYearId: temp.id })).count, 0)
  assert.deepEqual(await periods.batchSave({ entities: extras }), {
    ids: ['p2', 'p3'],
  })
  assert.equal(
    (await periods.batchDelete({ ids: ['p3'] })).message,
    'academicPeriods batch deleted',
  )
  assert.equal(
    (await periods.delete({ id: 'p2' })).message,
    'academicPeriods p2 deleted',
  )
  assert.deepEqual(
    await slots.batchSave({
      entities: [{ ...slot, id: 's2', order: 2, academicYearId: temp.id }],
    }),
    { ids: ['s2'] },
  )
  await slots.batchDelete({ ids: ['s2'] })
  await slots.delete({ id: slot.id })
  await years.delete({ id: temp.id })
  assert.equal(
    (await commands.publishAcademicPeriod({ academicPeriodId: period.id }))
      .isPublished,
    true,
  )
  assert.equal(
    (await commands.publishAcademicYear({ academicYearId: year.id })).status,
    'published',
  )
  const next = await commands.createAcademicYear({
    ...yearDraft,
    schoolId,
    id: 'next',
    name: '2027',
    startDate: '2027-01-01',
    endDate: '2027-12-31',
  })
  await assert.rejects(
    commands.publishAcademicYear({ academicYearId: next.id }),
    { code: reference.alreadyPublished },
  )
  await assert.rejects(periods.delete({ id: period.id }), {
    code: 'ACADEMIC_PERIOD_NOT_DRAFT',
  })
  const archived = await commands.archiveAcademicYear({
    academicYearId: year.id,
  })
  assert.equal(archived.status, 'archived')
  await assert.rejects(years.save({ ...archived, name: 'Changes' }), {
    code: 'ACADEMIC_YEAR_ARCHIVED',
  })
  await commands.publishAcademicYear({ academicYearId: next.id })
  const count = await onboarding.applyStructureTemplate({
    ...schoolSetup(schoolId, crypto.randomUUID()).structure,
    academicYearId: next.id,
  })
  assert.equal(count.classGroupCount, 2)
  const fallback = await periods.list({ academicYearId: next.id })
  assert.equal(fallback.length, 3)
  assert.ok(fallback.every((p) => !p.isPublished))
  assert.equal((await onboarding.completeWizard({})).wizardCompleted, true)
  console.log(
    'PASS Staff calendar creation, revision, dependency guards, atomic batch edits, publication, archive and dataset terms',
  )
}
