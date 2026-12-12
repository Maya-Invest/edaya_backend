import assert from 'node:assert/strict'
import type { createSchoolClient } from '../../edaya_frontend/.generated/api-client/src/index'
import { published } from '../scripts/onboarding'
import { schoolSetup } from './school-setup'
import type { onboardingReference } from './onboarding-reference'
type Client = ReturnType<typeof createSchoolClient>
type Baseline = Awaited<ReturnType<typeof onboardingReference>>
type Caller = (changes: Record<string, string>) => Client

export async function verifyOnboarding(
  origin: string,
  client: Caller,
  token: string,
  creationInvitationId: string,
  otherInvitation: string,
  expected: Baseline,
  admin: Client['platformUsers'],
) {
  const jwt = await fetch(origin + '/auth/edaya/access-token', {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
      'X-Edaya-Client': 'native',
      Authorization: 'Bearer ' + token,
    },
    body: JSON.stringify({ resource: origin }),
  })
  assert.equal(jwt.status, 200)
  const { accessToken } = await jwt.json()
  const auth = {
    Authorization: 'Bearer ' + accessToken,
    'X-Actor-Id': '',
    'X-Actor-Kind': '',
    'X-School-Id': '',
  }
  const caller = client(auth)
  const api = caller.onboarding
  const schoolId = crypto.randomUUID()
  const draft = schoolSetup(schoolId, crypto.randomUUID())
  const payload = { ...draft, creationInvitationId }
  assert.deepEqual((await api.listDatasets()).datasets, published.choices)
  assert.deepEqual(
    await api.getDataset(payload.structure.dataset),
    published.dataset,
  )
  assert.deepEqual(await api.listStructureTemplates(), {
    countryCode: 'FR',
    templates: [],
  })
  for (const [country, choices] of [
    ['Côte d’Ivoire', published.choices],
    ['FR', []],
  ] as const) {
    const path =
      '/core/onboarding/datasets?country=' + encodeURIComponent(country)
    assert.deepEqual(
      (await (await fetch(origin + path, { headers: auth })).json()).datasets,
      choices,
    )
  }
  await assert.rejects(
    api.getDataset({ id: 'ci-general-secondary', version: '0.1.0' }),
    { code: 'UNKNOWN_ONBOARDING_DATASET' },
  )
  await assert.rejects(api.provision(draft), { status: 503 })
  await assert.rejects(
    api.provision({ ...payload, creationInvitationId: otherInvitation }),
    { code: 'CREATION_INVITATION_REQUIRED' },
  )
  await assert.rejects(
    api.provision({
      ...payload,
      school: {
        ...draft.school,
        periods: [...draft.school.periods, ...draft.school.periods],
      },
    }),
    { code: 'ACADEMIC_CALENDAR_INVALID' },
  )
  await assert.rejects(
    api.provision({
      ...payload,
      invites: [{ role: 'cpe', email: 'creator@example.test' }],
    }),
    { code: 'STAFF_INVITE_OWNER_EMAIL' },
  )
  assert.deepEqual((await caller.authorization.profiles()).profiles, [])
  const result = await api.provision(payload)
  assert.equal(result.schoolId, schoolId)
  assert.equal(result.replayed, undefined)
  const { phases, ...structure } = expected.result.structure!
  assert.deepEqual(result.structure, structure)
  assert.deepEqual(
    result.phases.map((v) => v.phase),
    expected.result.phases.map((v) => v.phase),
  )
  assert.deepEqual(result.staff, expected.result.staff)
  assert.deepEqual(result.status, expected.result.status)
  assert.deepEqual(await api.provision(payload), {
    ...result,
    replayed: expected.replay.replayed,
  })
  await assert.rejects(
    api.provision({ ...payload, school: { ...draft.school, name: 'Changed' } }),
    { code: 'COMMAND_REPLAY_CONFLICT' },
  )
  const [profile] = (await caller.authorization.profiles()).profiles
  assert.equal(profile.schoolId, schoolId)
  const selected = client({
    ...auth,
    'X-Actor-Id': profile.actorId,
    'X-Actor-Kind': 'staff',
    'X-School-Id': schoolId,
    'X-Academic-Year-Id': result.yearId,
  })
  assert.deepEqual(await selected.onboarding.accountStatus(), result.status)
  assert.deepEqual(
    await selected.onboarding.completeWizard({ maxReachedStep: 2 }),
    result.status,
  )
  const { school, years, periods } = await selected.queries.getAcademicContext({
    schoolId,
  })
  assert.equal(school.name, payload.school.name)
  assert.equal(years.length, 1)
  assert.equal(years[0].id, result.yearId)
  assert.equal(periods.length, 1)
  assert.equal(periods[0].id, result.periodId)
  assert.equal(periods[0].isPublished, true)
  assert.deepEqual(
    await api.registerSchool({
      name: school.name,
      timeZone: school.timeZone,
      creationInvitationId,
    }),
    school,
  )
  const { classes, grades } = await selected.queries.getStaffShellSupplement({
    schoolId,
  })
  assert.equal(grades.length, 1)
  assert.equal(grades[0].name, expected.sample.gradeLevels[1].data.name)
  assert.equal(
    grades[0].gradingPolicies[0].scale.ranges.length,
    expected.sample.gradeScales[1].ranges.length,
  )
  assert.deepEqual(classes.map((c) => c.name).sort(), ['4ème A', '4ème B'])
  assert.ok(
    classes.every(
      (c) =>
        c.capacity === 30 &&
        c.attendanceMode === expected.sample.classGroups[1].data.attendanceMode,
    ),
  )
  const employees = await selected.entities.staffMembers.list({ schoolId })
  assert.equal(employees.length, 2)
  assert.equal(
    employees.find((e) => e.profileRole === 'cpe')?.firstName,
    'Marie',
  )
  const [consumed] = (
    await admin.listCreationInvitations({ search: 'creator@' })
  ).items
  assert.equal(consumed.status, 'consumed')
  assert.equal(consumed.schoolId, schoolId)
  assert.equal(consumed.onboardingCompleted, true)
  await assert.rejects(
    selected.onboarding.applyStructureTemplate(payload.structure),
    { code: 'STRUCTURE_ALREADY_CONFIGURED' },
  )
  assert.equal(
    (
      await selected.onboarding.inviteStaffMembers({
        invites: [{ email: 'another.invited@example.org', role: 'accountant' }],
      })
    ).invitedCount,
    1,
  )
  console.log(
    'PASS owner admission, school creation, calendar, curriculum, staff invitation, rollback and replay against pinned service',
  )
}
