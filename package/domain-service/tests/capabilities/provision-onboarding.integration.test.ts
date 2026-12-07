import { ActorAssuranceLevel, createStaffActorMetadata } from '@edaya/authorization'
import { initializePlatformSettings, initialSchoolPolicy, legacyPlatformSettings, provisionOnboarding } from '@edaya/service'
import { describe, expect, spyOn, test } from 'bun:test'
import { createTestApp as createSchoolTestApp } from '../support/create-test-app'
import { createOnboardingTestDataset } from '../support/onboarding-dataset'

async function createTestApp(...args: Parameters<typeof createSchoolTestApp>) {
  const fixture = await createSchoolTestApp(...args)
  await initializePlatformSettings(fixture.schoolRepositories.administration, fixture.atomicExecution, legacyPlatformSettings({ accountInvitationsEnabled: false }))
  return fixture
}

function typicalInput(schoolId: string, requestId: string) {
  return {
    schoolId,
    requestId,
    school: {
      name: 'Lycée Replay',
      timeZone: 'Africa/Abidjan',
      city: 'Abidjan',
      country: 'CI',
      academicYearLabel: '2026-2027',
      academicYearStart: '2026-09-01',
      academicYearEnd: '2027-07-03',
      periodType: 'trimester' as const,
      periods: [{ label: 'Trimestre 1', start: '2026-09-01', end: '2026-12-19' }],
    },
    structure: {
      templates: ['ci-college'],
      dataset: createOnboardingTestDataset(),
      levels: [{
        gradeLevelId: 'ci-college:4EME',
        classCount: 1,
        capacity: 30,
        classNamingMode: 'numerical' as const,
      }],
    },
  }
}

describe('provisionOnboarding journal', () => {
  test('suspended target schools deny provisioning and receipt replay independently of the selected actor', async () => {
    const schoolId = crypto.randomUUID()
    const subjectId = 'suspended-owner'
    const actor = createStaffActorMetadata({ schoolId, subjectId, staffMemberId: 'suspended-staff', requestId: 'test', authenticatedAt: new Date(), assuranceLevel: ActorAssuranceLevel.Strong })
    const fixture = await createTestApp(actor, { owner: true })
    const input = typicalInput(schoolId, crypto.randomUUID())
    const session = { user: { id: subjectId, emailVerified: true }, session: { assuranceLevel: ActorAssuranceLevel.Strong } }
    const options = { allowPublicSchoolRegistration: false, existingActor: actor }
    await provisionOnboarding(fixture.application, session, input, options)
    await fixture.atomicExecution.execute(() => fixture.schoolRepositories.administration.put('school', schoolId, { ...initialSchoolPolicy, active: false, reason: 'Pause provisioning' }, 0, schoolId))
    await expect(provisionOnboarding(fixture.application, session, input, options)).rejects.toMatchObject({ code: 'SCHOOL_SUSPENDED' })
    await expect(provisionOnboarding(fixture.application, session, { ...input, requestId: crypto.randomUUID(), creationInvitationId: 'unrelated-invitation' }, options)).rejects.toMatchObject({ code: 'SCHOOL_SUSPENDED' })
  })

  test('does not elevate an unverified or explicitly standard owner session', async () => {
    const fixture = await createTestApp()
    for (const session of [
      { user: { id: 'unverified-owner', emailVerified: false } },
      { user: { id: 'standard-owner', emailVerified: true }, session: { assuranceLevel: ActorAssuranceLevel.Standard } },
    ]) {
      const schoolId = crypto.randomUUID()
      await expect(provisionOnboarding(fixture.application, session, typicalInput(schoolId, crypto.randomUUID()), {
        allowPublicSchoolRegistration: false,
        trustedAdmission: true as const,
      })).rejects.toMatchObject({ code: 'forbidden' })
      expect(await fixture.schoolRepositories.schools.findById(schoolId)).toBeUndefined()
      expect(await fixture.schoolRepositories.staffMembers.findOne({ subjectId: session.user.id })).toBeUndefined()
    }
  })

  test('preserves verified phone-session assurance when provisioning an owner without email', async () => {
    const fixture = await createTestApp()
    const schoolId = crypto.randomUUID()
    const session = {
      user: { id: 'phone-provision-owner', emailVerified: false },
      session: { assuranceLevel: ActorAssuranceLevel.Verified },
    }
    const result = await provisionOnboarding(
      fixture.application,
      session,
      typicalInput(schoolId, crypto.randomUUID()),
      { allowPublicSchoolRegistration: false, trustedAdmission: true as const },
    )
    expect(result.status.wizardCompleted).toBe(true)
    expect((await fixture.schoolRepositories.staffMembers.findOne({ subjectId: session.user.id }))?.schoolId).toBe(schoolId)
  })

  test('replays an identical committed request and rejects a changed payload', async () => {
    const fixture = await createTestApp()
    const schoolId = crypto.randomUUID()
    const requestId = crypto.randomUUID()
    const session = {
      user: {
        id: 'provision-owner',
        email: 'provision-owner@school.edu',
        name: 'Provision Owner',
        emailVerified: true,
      },
    }
    const options = { allowPublicSchoolRegistration: false, trustedAdmission: true as const }

    const first = await provisionOnboarding(
      fixture.application,
      session,
      typicalInput(schoolId, requestId),
      options,
    )
    expect(first.schoolId).toBe(schoolId)
    expect(first.replayed).toBeFalsy()
    expect(first.status.wizardCompleted).toBe(true)

    const replay = await provisionOnboarding(
      fixture.application,
      session,
      typicalInput(schoolId, requestId),
      options,
    )
    expect(replay.schoolId).toBe(schoolId)
    expect(replay.replayed).toBe(true)
    expect(await fixture.schoolRepositories.schools.count()).toBe(2)
    const changed = typicalInput(schoolId, requestId)
    changed.structure.dataset.templates[0]!.gradeLevels[0]!.subjects[0]!.coefficient = 8
    await expect(provisionOnboarding(fixture.application, session, changed, options)).rejects.toMatchObject({ code: 'COMMAND_REPLAY_CONFLICT' })
    const otherVersion = typicalInput(schoolId, requestId)
    otherVersion.structure.dataset.version = '1.0.1'
    await expect(provisionOnboarding(fixture.application, session, otherVersion, options)).rejects.toMatchObject({ code: 'COMMAND_REPLAY_CONFLICT' })

    await expect(provisionOnboarding(
      fixture.application,
      session,
      {
        ...typicalInput(schoolId, requestId),
        school: {
          ...typicalInput(schoolId, requestId).school,
          name: 'Changed School',
        },
      },
      options,
    )).rejects.toMatchObject({ code: 'COMMAND_REPLAY_CONFLICT' })
  })

  test('rolls back a failed provision so a later request can succeed', async () => {
    const fixture = await createTestApp()
    const schoolId = crypto.randomUUID()
    const failedRequestId = crypto.randomUUID()
    const session = {
      user: {
        id: 'retry-owner',
        email: 'retry-owner@school.edu',
        name: 'Retry Owner',
        emailVerified: true,
      },
    }

    await expect(provisionOnboarding(
      fixture.application,
      session,
      {
        ...typicalInput(schoolId, failedRequestId),
        structure: {
          templates: ['ci-unknown'],
          dataset: createOnboardingTestDataset(),
          levels: typicalInput(schoolId, failedRequestId).structure.levels,
        },
      },
      { allowPublicSchoolRegistration: false, trustedAdmission: true as const },
    )).rejects.toMatchObject({ code: 'UNKNOWN_STRUCTURE_TEMPLATE' })

    expect(await fixture.schoolRepositories.schools.findById(schoolId)).toBeUndefined()

    const retry = await provisionOnboarding(
      fixture.application,
      session,
      typicalInput(schoolId, crypto.randomUUID()),
      { allowPublicSchoolRegistration: false, trustedAdmission: true as const },
    )
    expect(retry.schoolId).toBe(schoolId)
    expect(retry.replayed).toBeFalsy()
  })
})

test('a late provisioning failure rolls back the school and all dataset records', async () => {
  const fixture = await createTestApp()
  const schoolId = crypto.randomUUID()
  const session = { user: { id: 'late-failure-owner', email: 'late-failure@school.edu', name: 'Owner', emailVerified: true } }
  const write = spyOn(fixture.application.repositories.reportModules, 'forSchool').mockImplementation(() => {
    throw new Error('late report failure')
  })
  try {
    await expect(provisionOnboarding(fixture.application, session, typicalInput(schoolId, crypto.randomUUID()), { allowPublicSchoolRegistration: false, trustedAdmission: true as const })).rejects.toThrow('late report failure')
  }
  finally {
    write.mockRestore()
  }
  expect(await fixture.schoolRepositories.schools.findById(schoolId)).toBeUndefined()
  for (const key of ['subjectCategories', 'academicDisciplines', 'academicYears', 'academicPeriods', 'gradeLevels', 'subjects', 'classGroups', 'gradeScales', 'reportModules'] as const)
    expect(await fixture.schoolRepositories[key].count({ schoolId })).toBe(0)
  const retry = await provisionOnboarding(fixture.application, session, typicalInput(schoolId, crypto.randomUUID()), { allowPublicSchoolRegistration: false, trustedAdmission: true as const })
  expect(retry.status.wizardCompleted).toBe(true)
})
