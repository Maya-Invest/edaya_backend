import { createTestApp } from '../../edaya_backend/package/domain-service/tests/support/create-test-app'
import {
  initializePlatformSettings,
  legacyPlatformSettings,
  provisionOnboarding,
} from '../../edaya_backend/package/domain-service/src/index'
import { published } from '../scripts/onboarding'
import { schoolSetup } from './school-setup'
export async function onboardingReference() {
  const fixture = await createTestApp()
  const r = fixture.schoolRepositories
  await initializePlatformSettings(
    r.administration,
    fixture.atomicExecution,
    legacyPlatformSettings({ accountInvitationsEnabled: true }),
  )
  const schoolId = crypto.randomUUID(),
    requestId = crypto.randomUUID()
  const draft = schoolSetup(schoolId, requestId)
  const input = {
    ...draft,
    structure: { ...draft.structure, dataset: published.dataset },
  }
  const session = {
    user: { id: 'new-owner', email: 'owner@example.org', emailVerified: true },
  }
  const execute = () =>
    provisionOnboarding(fixture.application, session, input, {
      trustedAdmission: true,
      allowPublicSchoolRegistration: false,
    })
  const result = await execute()
  const replay = await execute()
  const sample: any = {}
  for (const table of [
    'schools',
    'staffMembers',
    'academicYears',
    'academicPeriods',
    'gradeLevels',
    'classGroups',
    'subjects',
    'classSubjects',
    'subjectMatters',
    'classSubjectMatters',
    'academicDisciplines',
    'subjectCategories',
    'gradeScales',
    'reportModules',
    'staffPermissionAssignments',
  ]) {
    const list = await (r as any)[table]?.list({})
    if (list) sample[table] = [list.length, list[0]]
  }
  return { result, replay, sample }
}
