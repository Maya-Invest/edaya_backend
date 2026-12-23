// Run after 'cargo xtask build fixtures'. Only local scheduler ticks and a synthetic transport.
import { fixtureClass } from './fixture-classes.mjs'
import assert from 'node:assert/strict'
import { generateKeyPairSync, randomBytes, randomUUID } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { setTimeout as delay } from 'node:timers/promises'
import { Miniflare, Response, convertV4MiniflareOptions } from 'miniflare'
import { queueOptions } from './queues.mjs'

const load = (name) => JSON.parse(readFileSync(name, 'utf8'))
const build = process.argv[2] ?? '.local/worker'
const cfg = load('apps/cloudflare/wrangler.staging.jsonc')
const platform = load('testing/backend/fixtures/platform.json')
platform.operators[0].permissions.push(
  'PLATFORM_INVITATION_MANAGE',
  'PLATFORM_INVITATION_READ',
)
platform.schools[0].policy.notifications = null
platform.schools[0].policy.automaticInvitations = true
const bindings = {
  ...cfg.vars, PAUSE_API: 'false', PAUSE_SCHEDULER: 'false', PAUSE_JOBS: 'false',
  EDAYA_PUBLIC_ORIGIN: 'http://127.0.0.1:9999',
  EDAYA_INVITATION_SECRET: randomBytes(32).toString('hex'),
  EDAYA_SIGNING_KEY: generateKeyPairSync('ec', {namedCurve:'P-256'}).privateKey.export({format:'der',type:'pkcs8'}).toString('base64url'),
  BETTER_AUTH_SECRET: randomBytes(32).toString('hex'),
  ACCOUNT_SECURITY_KEYS: JSON.stringify({
    v1: randomBytes(32).toString('base64'),
  }),
  EDAYA_PLATFORM_FIXTURES: JSON.stringify(platform),
  REQUIRE_PRIVILEGED_TOTP: 'false',
  AUTH_TERMS_MODE: 'off',
}
const sent = []
const teacherTokens = []
const deadLetters = []
let failNext = false
let attempts = 0
const transport = async (request) => {
  const path = new URL(request.url).pathname
  if (path === '/controls') return Response.json({ subjects: [] })
  assert.ok(['/invite', '/deliver'].includes(path))
  const item = await request.json()
  if (path === '/invite') {
    const link = new URL(item.invitePath, bindings.WEBAPP_ORIGIN)
    assert.equal(link.origin, 'https://staging.app.edayaplus.com')
    // Only xtask's frozen reference comparison expects the historical selector.
    assert.equal(link.search, process.argv[3] === '--archived-invitation-hint' ? '?b=1' : '')
    if (item.actorKind) {
      assert.equal(link.pathname, '/invite/' + item.actorKind + '/' + item.token)
      assert.equal(link.hash, '')
      if (item.actorKind === 'teacher') teacherTokens.push(item.token)
    } else {
      assert.equal(link.pathname, '/invite/school-creation/link')
      assert.equal(link.hash, '#token=' + item.token)
    }
  }
  if (path === '/deliver') {
    attempts++
    if (failNext) {
      failNext = false
      return Response.json({}, { status: 429 })
    }
  }
  sent.push([path, item.email ?? item.destination])
  return Response.json({})
}
const options = () =>
  convertV4MiniflareOptions({
    cf: false,
    host: '127.0.0.1',
    workers: [
      {
        name: cfg.name,
        compatibilityDate: cfg.compatibility_date,
        bindings,
        modules: [
          { type: 'ESModule', path: resolve(build, 'index.js') },
          {
            type: 'CompiledWasm',
            path: resolve(build, 'index_bg.wasm'),
          },
        ],
        durableObjects: Object.fromEntries(
          cfg.durable_objects.bindings.map((b) => [
            b.name,
            { className: fixtureClass(b.class_name), useSQLite: true },
          ]),
        ),
        ...queueOptions(cfg),
        serviceBindings: { TEST_TRANSPORT: transport },
        outboundService: () => {
          throw Error('External requests disabled')
        },
      },
      {
        name: 'test-dead-letters',
        compatibilityDate: cfg.compatibility_date,
        modules: [
          {
            type: 'ESModule',
            path: resolve(build, 'dead-letter-test.js'),
            contents: `export default {
            async queue(batch, env) {
              for (const message of batch.messages) {
                await env.CAPTURE.fetch("https://fixture.internal/dlq", {
                  method: "POST", body: JSON.stringify(message.body)
                })
              }
            }
          }`,
          },
        ],
        queueConsumers: {
          [cfg.queues.consumers[0].dead_letter_queue]: { maxBatchTimeout: 0 },
        },
        serviceBindings: {
          CAPTURE: async (request) => {
            deadLetters.push(await request.json())
            return Response.json({})
          },
        },
        outboundService: () => {
          throw Error('External requests disabled')
        },
      },
    ],
  })
const mf = new Miniflare(options())
async function rpc(binding, name, input) {
  const annual = input.path === '/core/commands/submit-attendance'
  const ns = await mf.getDurableObjectNamespace(annual ? 'SCHOOL_YEARS' : binding)
  const target = annual ? {schoolYear:[name,'y1']} : binding === 'SCHOOLS' ? {school:name} : 'platform'
  const address = binding === 'ACCOUNTS' ? name : 'v1/' + JSON.stringify(target)
  const body = annual ? {version:1,target,request:{execute:input}} : input
  const result = await ns
    .get(ns.idFromName(address))
    .fetch('https://edaya.internal/' + (annual ? 'partition' : 'dispatch'), {
      method: 'POST',
      body: JSON.stringify(body),
    })
  const data = await result.json()
  assert.equal(
    result.status,
    200,
    (input.path ?? input.action) +
      ' ' +
      (data?.code ?? data?.message ?? result.status),
  )
  return data
}
async function identity(action, body) {
  const result = await rpc('ACCOUNTS', 'v1/{"account":"fixture-runner"}', {
    action,
    body,
    ip: '127.0.0.1',
  })
  assert.ok(result.ok, result.error)
  return result.ok
}
const principal = (subject) => ({ subject, assurance: 'verified' })
const admin = (path, body) =>
  rpc('PLATFORM', 'platform', {
    principal: principal('admin'),
    method: 'POST',
    path,
    body,
  })
try {
  const {
    delivery: { challenge, code },
  } = await identity('otp/start', {
    kind: 'email',
    value: 'family@example.test',
    requestId: randomUUID(),
  })
  const {
    body: { proof },
  } = await identity('otp/verify', { challenge, code })
  const {
    credential,
    body: {
      user: { id: owner },
    },
  } = await identity('registration/complete', { challenge, proof })
  const [fixture] = load('testing/backend/fixtures/schools.json')
  fixture.school.ownerSubjectId = 'owner'
  bindings.EDAYA_FIXTURES = JSON.stringify([fixture]).replaceAll(
    '"owner"',
    JSON.stringify(owner),
  )
  await mf.setOptions(options())
  const policy = await admin('internal-school-policy', 'eden')
  const command = (path, body) =>
    rpc('SCHOOLS', 'eden', {
      principal: principal(owner),
      method: 'POST',
      school: 'eden',
      actor: 'staff-id',
      kind: 'staff',
      policy,
      path: '/core/commands/' + path,
      body,
    })
  const start = Date.now()
  const queue = await mf.getQueueProducer('NOTIFICATION_JOBS', cfg.name)
  const invalid = { invalid: randomUUID() }
  await queue.send(invalid)
  const issue = {
    requestId: randomUUID(),
    email: 'head@example.test',
    locale: 'en',
  }
  const issued = await admin('/core/platform/creation-invitations/issue', issue)
  await admin('/core/platform/creation-invitations/issue', issue)
  const teacher = {
    id: 'invited-teacher',
    requestId: randomUUID(),
    firstName: 'Sam',
    lastName: 'Jones',
    schoolId: 'eden',
    email: 'teacher@example.test',
  }
  await command('register-teacher', teacher)
  await command('send-account-invitation', {
    kind: 'teacher',
    targetId: teacher.id,
    contactChannel: 'email',
    contactValue: teacher.email,
  })
  await command('register-guardian', {
    id: 'invitee',
    requestId: randomUUID(),
    firstName: 'Kat',
    lastName: 'Jones',
    schoolId: 'eden',
    email: 'profile@example.test',
    sendAccountInvitation: true,
  })
  const placement = await command('enroll-student', {
    studentId: 's1',
    classGroupId: 'a',
    id: 'e1',
    enrolledAt: '2026-09-01T00:00:00Z',
  })
  const attendance = (date) =>
    command('submit-attendance', {
      requestId: randomUUID(),
      expectedVersion: 0,
      occurrence: { kind: 'daily', classGroupId: 'a', date },
      entries: [{ status: 'absent', studentId: 's1' }],
    })
  const submission = load('testing/application/fixtures/attendance.json')
  const sheet = await command('submit-attendance', submission)
  assert.deepEqual(await command('submit-attendance', submission), sheet)
  for (let i = 0; i < 100 && sent.length < 4; i++) await delay(50)
  const elapsed = Date.now() - start
  await delay(400)
  assert.deepEqual(sent.sort(), [
    ['/deliver', 'family@example.test'],
    ['/invite', 'head@example.test'],
    ['/invite', 'profile@example.test'],
    ['/invite', teacher.email],
  ])
  assert.equal(teacherTokens.length, 1)
  const verified = await mf.dispatchFetch(
    bindings.EDAYA_PUBLIC_ORIGIN + '/public/invitation-claims/verify',
    {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ token: teacherTokens[0] }),
    },
  )
  assert.equal(verified.status, 200)
  assert.equal((await verified.json()).action, 'register')
  console.log('Queue dispatch passed without cron in ' + elapsed + ' ms')
  const revoked = await admin('/core/platform/creation-invitations/act', {
    requestId: randomUUID(),
    id: issued.id,
    revision: issued.revision,
    action: 'revoke',
  })
  assert.equal(revoked.status, 'revoked')
  failNext = true
  await attendance('2026-09-03')
  for (let i = 0; i < 300 && sent.length < 5; i++) await delay(50)
  assert.equal(attempts, 3)
  assert.equal(sent.length, 5)
  assert.deepEqual(sent[4], ['/deliver', 'family@example.test'])
  console.log(
    'Invitation revision and scheduled retry after a provider throttle passed',
  )
  for (let i = 0; i < 450 && !deadLetters.length; i++) await delay(50)
  assert.deepEqual(deadLetters, [invalid])
  assert.equal(sent.length, 5)
  console.log(
    'Malformed message reached the dead-letter queue without blocking valid messages',
  )
  // Commit to the durable outbox before restarting the Worker. Each flag
  // must stop cron from publishing the pending invitation independently.
  const pending = { ...issue, email: 'recover@example.test', requestId: randomUUID() }
  const restart = async (jobs, scheduler) => {
    bindings.PAUSE_JOBS = String(jobs)
    bindings.PAUSE_SCHEDULER = String(scheduler)
    await mf.setOptions(options())
  }
  const tick = async () => (await mf.getWorker(cfg.name)).scheduled({ cron: '*/5 * * * *' })
  await restart(true, false)
  await admin('/core/platform/creation-invitations/issue', pending)
  await tick()
  await delay(250)
  assert.equal(sent.length, 5)
  await restart(false, true)
  await tick()
  await delay(250)
  assert.equal(sent.length, 5)
  await restart(false, false)
  await tick()
  for (let i = 0; i < 100 && sent.length === 5; i++) await delay(50)
  await tick()
  await delay(500)
  assert.deepEqual(sent.slice(5), [['/invite', pending.email]])
  console.log('Independent job and scheduler pauses recovered one delivery')
  // Precondition the invitation through the existing private command. Drive
  // the complete cross-owner workflow through its public endpoint twice.
  const accepted = await admin('/core/platform/creation-invitations/issue', {
    ...issue,
    email: 'family@example.test',
    requestId: randomUUID(),
  })
  await admin('internal-claim-accept', {
    id: accepted.id,
    requestId: randomUUID(),
    subjectId: owner,
    version: 1,
  })
  const token = await mf.dispatchFetch(
    bindings.EDAYA_PUBLIC_ORIGIN + '/auth/edaya/access-token',
    {
      method: 'POST',
      headers: {
        Authorization: 'Bearer ' + credential,
        'X-Edaya-Client': 'native',
        'Content-Type': 'application/json',
      },
      body: JSON.stringify({ resource: bindings.EDAYA_PUBLIC_ORIGIN }),
    },
  )
  assert.equal(token.status, 200)
  const { accessToken } = await token.json()
  const batch = load('testing/application/fixtures/document-batch.json')
  const issuedBatch = await command('request-document-issuance-batch', batch)
  assert.deepEqual(await command('request-document-issuance-batch', batch), issuedBatch)
  assert.ok(issuedBatch.items[1].issuanceId)
  assert.notEqual(issuedBatch.items[1].issuanceId, 'untrusted')
  assert.ok(placement.createdAt)
  assert.equal(issuedBatch.items[0].failureCode, 'DOCUMENT_SOURCE_MISSING')
  const provision = load('testing/application/fixtures/provision.json')
  let saved
  provision.creationInvitationId = accepted.id
  for (const replayed of [false, true]) {
    const response = await mf.dispatchFetch(
      bindings.EDAYA_PUBLIC_ORIGIN + '/core/onboarding/provision',
      {
        method: 'POST',
        headers: {
          Authorization: 'Bearer ' + accessToken,
          'Content-Type': 'application/json',
        },
        body: JSON.stringify(provision),
      },
    )
    const data = await response.json()
    assert.equal(response.status, 200, data.code ?? data.message)
    assert.equal(data.replayed ?? false, replayed)
    const { yearId, periodId } = data
    assert.ok(yearId && periodId)
    if (replayed) assert.deepEqual({yearId, periodId}, saved)
    saved = {yearId, periodId}
  }
  console.log('School provision and idempotent replay passed')
} finally {
  await mf.dispose()
}
