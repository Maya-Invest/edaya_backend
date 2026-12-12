import { createTestApp } from '../../edaya_backend/package/domain-service/tests/support/create-test-app'
import { createTestStaffActor } from '../../edaya_backend/package/domain-service/tests/support/test-actor'
import { yearDraft, periodDraft, slotDraft } from './academic'
export async function academicReference() {
  const schoolId = 'calendar-reference'
  const { app } = await createTestApp(createTestStaffActor(schoolId), {
    owner: true,
  })
  const setup = app.setupWorkflow
  const year = await setup.createAcademicYear({
    ...yearDraft,
    schoolId,
    startDate: new Date(yearDraft.startDate),
    endDate: new Date(yearDraft.endDate),
  })
  const period = await setup.createAcademicPeriod({
    ...periodDraft,
    schoolId,
    startDate: new Date(periodDraft.startDate),
    endDate: new Date(periodDraft.endDate),
  })
  const slot = await setup.configurePeriodDefinition(slotDraft)
  const rejected = async (run: () => Promise<unknown>) => {
    try {
      await run()
    } catch (error) {
      if (error instanceof Error && 'code' in error) return error.code
      throw error
    }
    throw Error('Expected calendar rejection')
  }
  const overlap = await rejected(() =>
    setup.createAcademicPeriod({
      ...periodDraft,
      id: 'other',
      schoolId,
      startDate: new Date('2026-05-31T12:00:00Z'),
      endDate: new Date('2026-07-10'),
    }),
  )
  await setup.publishAcademicPeriod({ academicPeriodId: period.id })
  await setup.publishAcademicYear({ academicYearId: year.id })
  await setup.createAcademicYear({
    id: 'next',
    schoolId,
    name: '2027',
    startDate: new Date('2027-01-01'),
    endDate: new Date('2027-12-31'),
  })
  const alreadyPublished = await rejected(() =>
    setup.publishAcademicYear({ academicYearId: 'next' }),
  )
  await setup.archiveAcademicYear({ academicYearId: year.id })
  return {
    year: year.data,
    period: period.data,
    slot: slot.data,
    overlap,
    alreadyPublished,
  }
}
