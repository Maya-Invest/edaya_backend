// Run after 'cargo xtask build fixtures'. No scheduler ticks or external providers.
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
  ...cfg.vars,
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
    const link = new URL(item.invitePath, 'https://app.example.test')
    assert.equal(link.search, '?b=1')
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
      (data.code ?? data.message ?? result.status),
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
  await command('enroll-student', {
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
  await attendance('2026-09-02')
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
} finally {
  await mf.dispose()
}
