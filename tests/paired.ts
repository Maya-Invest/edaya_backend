// The four V1 acceptance journeys through both real HTTP routers.
import assert from 'node:assert/strict'
import { generateKeyPairSync, sign } from 'node:crypto'
import { resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { convertV4MiniflareOptions, Miniflare } from 'miniflare'
import { createSchoolClient } from '../../edaya_frontend/.generated/api-client/src/index'
import { createPlatformTransport } from '../../edaya_frontend/apps/webadmin/src/lib/api/platform-transport'
import {
  original,
  resetServiceTestDatabases,
  closeServiceTestDatabases,
} from './legacy'
import schools from './schools.json'
import administration from './platform.json'

assert.equal(process.env.NODE_ENV, 'test')
const issuer = 'http://localhost:9999'
const { privateKey, publicKey } = generateKeyPairSync('ec', {
  namedCurve: 'P-256',
})
const jwks = {
  keys: [
    { ...publicKey.export({ format: 'jwk' }), kid: 'paired', alg: 'ES256' },
  ],
}
function token(sub: string) {
  const iat = Math.floor(Date.now() / 1000)
  const encode = (v: unknown) =>
    Buffer.from(JSON.stringify(v)).toString('base64url')
  const body =
    encode({ alg: 'ES256', kid: 'paired' }) +
    '.' +
    encode({
      iss: issuer,
      aud: issuer,
      sub,
      iat,
      auth_time: iat,
      exp: iat + 300,
      email_verified: true,
      amr: ['otp'],
    })
  return (
    body +
    '.' +
    sign('sha256', Buffer.from(body), {
      key: privateKey,
      dsaEncoding: 'ieee-p1363',
    }).toString('base64url')
  )
}
const seed = structuredClone(schools[0])
// The pinned PostgreSQL directory uses French ICU ordering for name pages.
seed.students[0].firstName = 'Élodie'
seed.students[1].firstName = 'Zola'
seed.students[2].firstName = 'Elodie'
seed.links = []
seed.school.ownerSubjectId = 'subject-test'
seed.staff[0].subjectId = 'subject-test'
seed.guardians[0].subjectId = 'family'
for (const p of seed.profiles)
  if (p.subjectId === 'owner')
    p.subjectId = p.kind === 'staff' ? 'subject-test' : 'family'
const platform = structuredClone(administration)
platform.operators = platform.operators.slice(0, 2)
platform.schools = platform.schools.slice(0, 1)
platform.schools[0].ownerSubjectId = 'subject-test'
platform.schools[0].name = seed.school.name

const enrollment = (studentId: string) => ({
  studentId,
  id: 'e-' + studentId,
  classGroupId: 'a',
  enrolledAt: '2026-09-01T00:00:00.000Z',
})
async function run(url: string, name: string) {
  const roles = {
    staff: token('subject-test'),
    guardian: token('family'),
    teacher: token('t-account'),
  }
  const operator = (sub: string) =>
    createSchoolClient(
      createPlatformTransport((path, init) =>
        fetch(url + path, {
          ...init,
          headers: { ...init?.headers, Authorization: 'Bearer ' + token(sub) },
        }),
      ),
    ).platformUsers
  const admin = operator('admin')
  const schools = await admin.listSchools({})
  const metrics = await admin.getMetrics({})
  assert.equal(metrics.schools, 1)
  assert.equal(schools.total, 1)
  assert.equal(schools.items[0].id, 'eden')
  await assert.rejects(operator('limited').getMetrics({}), { status: 403 })
  const client = createSchoolClient({
    async request(method, path, options) {
      const response = await fetch(url + path, {
        method,
        headers: {
          'X-School-Id': 'eden',
          'X-Actor-Kind': 'staff',
          'X-Actor-Id': 'staff-id',
          Authorization: 'Bearer ' + roles.staff,
          'Content-Type': 'application/json',
        },
        body: JSON.stringify(options?.body),
      })
      const text = await response.text()
      if (!response.ok)
        throw Object.assign(new Error(path + ' ' + text), {
          status: response.status,
          body: text,
        })
      return JSON.parse(text)
    },
  })
  const page = await client.queries.getStudentDirectory({
    sort: 'name',
    offset: 1,
    limit: 1,
  })
  assert.equal(page.total, 3)
  assert.equal(page.rows[0].firstName, 'Élodie', name + ' directory paging')
  await assert.rejects(
    client.commands.linkGuardianToStudent({
      id: 'early',
      guardianId: 'guardian-id',
      studentId: 's3',
    }),
    (err) => err.status === 403 && JSON.parse(err.body).code === 'forbidden',
  )
  const race = await Promise.allSettled(
    ['s1', 's2'].map((id) => client.commands.enrollStudent(enrollment(id))),
  )
  const winners = race.filter((v) => v.status === 'fulfilled')
  if (winners.length !== 1)
    throw new Error(name + ' enrollment ' + JSON.stringify(race))
  const winner = winners[0].value
  const lost = race.find((v) => v.status === 'rejected')!.reason
  assert.equal(lost.status, 409)
  assert.equal(JSON.parse(lost.body).code, 'CLASS_GROUP_CAPACITY_EXCEEDED')
  const studentId = winner.studentId
  assert.ok(['s1', 's2'].includes(studentId))
  const roster = await client.queries.getClassRosterMemberIds({
    classGroupId: 'a',
  })
  assert.deepEqual(roster.studentIds, [studentId])
  const replay = await client.commands.enrollStudent(enrollment(studentId))
  assert.equal(replay.id, winner.id)
  await client.commands.linkGuardianToStudent({
    id: 'family-link',
    studentId,
    guardianId: 'guardian-id',
  })
  const cfg = resolve('../edaya_mobile/.dart_tool/package_config.json')
  const flutter = fileURLToPath((await Bun.file(cfg).json()).flutterRoot)
  const command = [
    process.env.DART_BIN ?? resolve(flutter, 'bin/cache/dart-sdk/bin/dart'),
    '--packages=' + cfg,
    'tests/paired.dart',
    url,
    studentId,
  ]
  const proc = Bun.spawn(command, {
    env: { ...process.env, EDAYA_PAIR: JSON.stringify(roles) },
    stdout: 'pipe',
    stderr: 'inherit',
    stdin: 'pipe',
  })
  const reader = proc.stdout.getReader()
  let output = ''
  try {
    while (!output.includes('\n')) {
      const { done, value } = await reader.read()
      if (done) throw new Error(name + ' mobile clients exited early')
      output += new TextDecoder().decode(value)
    }
    const mobile = JSON.parse(output)
    const staff = await client.queries.getSchoolOverview({
      schoolId: 'eden',
      academicYearId: 'y1',
      referenceDate: '2026-09-07',
    })
    assert.equal(staff.kpis.absencesToday, 1)
    await client.commands.updateGuardianProfile({
      guardianId: 'guardian-id',
      hasAccess: false,
    })
    proc.stdin.write('revoked\n')
    await proc.stdin.flush()
    assert.equal(await proc.exited, 0)
    const result = {
      school: schools.items[0].name,
      total: metrics.schools,
      roleDenial: 403,
      placements: roster.studentIds.length,
      conflict: lost.status,
      enrolled: winner.status,
      attendance: staff.kpis.absencesToday,
      mobile,
    }
    console.log(
      'PASS ' + name + ' Admin, Staff, Teacher and Guardian HTTP workflows',
      result,
    )
    return result
  } finally {
    if (proc.exitCode === null) proc.kill()
  }
}

try {
  const service = await original(seed, platform.operators, {
    issuer,
    audience: issuer,
    jwks,
  })
  const legacy = Bun.serve({
    hostname: '127.0.0.1',
    port: 0,
    fetch: (req) => service.fetch(req),
  })
  const expected = await run(legacy.url.origin, 'TypeScript').finally(() =>
    legacy.stop(true),
  )
  const mf = new Miniflare(
    convertV4MiniflareOptions({
      cf: false,
      host: '127.0.0.1',
      workers: [
        {
          name: 'paired-edaya',
          compatibilityDate: '2026-10-23',
          modules: [
            { type: 'ESModule', path: resolve('.local/worker/index.js') },
            {
              type: 'CompiledWasm',
              path: resolve('.local/worker/index_bg.wasm'),
            },
          ],
          durableObjects: {
            SCHOOLS: { className: 'School', useSQLite: true },
            PLATFORM: { className: 'Platform', useSQLite: true },
          },
          bindings: {
            EDAYA_ISSUER: issuer,
            EDAYA_AUDIENCE: issuer,
            EDAYA_JWKS: JSON.stringify(jwks),
            EDAYA_PLATFORM_FIXTURES: JSON.stringify(platform),
            EDAYA_FIXTURES: JSON.stringify([seed]),
            EDAYA_ORIGINS: issuer,
          },
        },
      ],
    }),
  )
  try {
    assert.deepEqual(await run((await mf.ready).origin, 'Rust'), expected)
  } finally {
    await mf.dispose()
  }
} finally {
  await resetServiceTestDatabases()
  await closeServiceTestDatabases()
}
