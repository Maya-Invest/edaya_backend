import assert from 'node:assert/strict'
import { demoData } from '../scripts/demo-data.mjs'
import { options, runSeed, validateTarget } from '../scripts/seed.mjs'

export async function checkDemo({
  mf,
  r2,
  auth,
  http,
  otp,
  native,
  origin,
  termsAcceptance,
}) {
  validateTarget()
  const { DEMO } = await mf.getBindings('seed-cli')
  const accounts = {
    staff: 'head@example.test',
    teacher: 'teacher@example.test',
    guardian: 'family@example.test',
  }
  const seed = options(['seed'], accounts)
  const verify = options(['verify'], accounts)
  const reset = options(['reset', '--confirm', 'edaya-staging-rs'], accounts)
  assert.throws(() => options(['reset'], accounts))
  assert.throws(() => options(['reset', '--confirm', 'production'], accounts))
  assert.throws(() =>
    options(['seed', '--url', 'https://example.com'], accounts),
  )
  assert.throws(() =>
    options(['seed'], { ...accounts, staff: accounts.teacher }),
  )
  const recipe = await demoData()
  assert.doesNotMatch(recipe, /@|\+225/)
  await http('/demo', seed, {}, 404)
  const modified = await DEMO.fetch('https://edaya.internal/demo', {
    method: 'POST',
    body: JSON.stringify({ ...seed, dataset: recipe + ' ' }),
  })
  assert.equal(modified.status, 409)
  await assert.rejects(runSeed(DEMO, seed), /verify the staff email first/)
  const users = []
  for (const [role, value] of Object.entries(accounts)) {
    const { challenge, code } = await otp(value)
    const { proof } = (await auth('otp/verify', { challenge, code })).data
    const headers = role === 'staff' ? {} : native
    const { data, cookie } = await auth(
      'registration/complete',
      { challenge, proof, termsAcceptance },
      headers,
    )
    const session =
      role === 'staff'
        ? { cookie: cookie.split(';')[0] }
        : { ...native, authorization: 'Bearer ' + data.token }
    const { accessToken } = (
      await auth('access-token', { resource: origin }, session)
    ).data
    const profiles = async () =>
      (
        await http('/core/authorization/profiles', undefined, {
          authorization: 'Bearer ' + accessToken,
        })
      ).data.profiles.map((p) => p.kind)
    assert.deepEqual(await profiles(), [])
    users.push({ role, profiles, accessToken })
  }
  await assert.rejects(runSeed(DEMO, verify), /demo_not_seeded/)
  await assert.rejects(runSeed(DEMO, reset), /demo_not_seeded/)
  const first = await runSeed(DEMO, seed)
  assert.equal(first.schools[0].students, 30)
  assert.equal(first.schools[0].reports, 30)
  assert.equal(first.schools[0].assessments, 35)
  assert.deepEqual((await runSeed(DEMO, seed)).schools, first.schools)
  assert.deepEqual((await runSeed(DEMO, verify)).schools, first.schools)
  await assert.rejects(
    runSeed(DEMO, { ...seed, emails: [...seed.emails].reverse() }),
    /demo_mapping_changed/,
  )
  async function checkProfiles() {
    for (const { role, profiles, accessToken } of users) {
      assert.deepEqual(
        await profiles(),
        role === 'staff' ? ['staff', 'staff'] : [role],
      )
      const headers = {
        authorization: 'Bearer ' + accessToken,
        'x-actor-kind': role,
        'x-actor-id': { staff: 'ci-st8', teacher: 'ci-t1', guardian: 'ci-g1' }[
          role
        ],
        'x-school-id': 'sch-edaya-ci-cocody',
        'x-academic-year-id': '2025-ci',
      }
      if (role === 'staff') {
        const { data } = await http(
          '/core/directory/students',
          undefined,
          headers,
        )
        assert.equal(data.total, 30)
      } else if (role === 'teacher') {
        const { data } = await http(
          '/core/queries/get-teacher-assignment-catalog',
          { academicYearId: '2025-ci' },
          headers,
        )
        assert.ok(data.assignments.length > 0)
      } else {
        const { data } = await http(
          '/core/guardian/child-choices',
          undefined,
          headers,
        )
        assert.equal(data.children.length, 2)
      }
    }
  }
  await checkProfiles()
  const key =
    'rust/schools/' +
    JSON.parse(recipe).schools[0].history.studentPhotos[0].storageKey
  await r2.delete(key)
  await assert.rejects(runSeed(DEMO, verify), /demo_portrait_missing/)
  assert.equal(await r2.get(key), null)
  assert.deepEqual((await runSeed(DEMO, reset)).schools, first.schools)
  await runSeed(DEMO, verify)
  await checkProfiles()
  const swapped = [seed.emails[0], seed.emails[2], seed.emails[1]]
  await runSeed(DEMO, { ...reset, emails: swapped })
  await runSeed(DEMO, { ...verify, emails: swapped })
  assert.deepEqual(await users[1].profiles(), ['guardian'])
  assert.deepEqual(await users[2].profiles(), ['teacher'])
  assert.equal((await r2.get('legacy/unchanged')).size, 20)
  console.log(
    'PASS private staging seed, account mapping, idempotency, reset, portrait and client profile checks',
  )
}
