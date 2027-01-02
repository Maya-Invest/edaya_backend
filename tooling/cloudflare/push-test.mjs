// Run after cargo xtask build fixtures. Intercept both real provider HTTP
// requests, without TEST_TRANSPORT (which would skip push preparation).
import assert from 'node:assert/strict'
import { generateKeyPairSync, randomBytes } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { setTimeout as delay } from 'node:timers/promises'
import { Miniflare, Response, convertV4MiniflareOptions } from 'miniflare'
import { checkAssertion } from './push-assertion.mjs'
import { fixtureClass } from './fixture-classes.mjs'
import { queueOptions } from './queues.mjs'

const load = path => JSON.parse(readFileSync(path))
const cfg = load('apps/cloudflare/wrangler.staging.jsonc')
const build = process.argv[2] ?? '.local/worker'
const origin = 'http://127.0.0.1:9999'
const platform = load('testing/backend/fixtures/platform.json')
platform.schools[0].policy.notifications = { enabled: ['push'], preferred: 'push' }
const pair = generateKeyPairSync('rsa', { modulusLength: 2048 })
const bindings = {
  ...cfg.vars, PAUSE_API: 'false', PAUSE_JOBS: 'false', EDAYA_PUBLIC_ORIGIN: origin,
  EDAYA_SIGNING_KEY: generateKeyPairSync('ec', { namedCurve: 'P-256' })
    .privateKey.export({ format: 'der', type: 'pkcs8' }).toString('base64url'),
  ACCOUNT_SECURITY_KEYS: JSON.stringify({ v1: randomBytes(32).toString('base64') }),
  BETTER_AUTH_SECRET: randomBytes(32).toString('hex'),
  REQUIRE_PRIVILEGED_TOTP: 'false', AUTH_TERMS_MODE: 'off',
  EDAYA_PLATFORM_FIXTURES: JSON.stringify(platform),
  FCM_SERVICE_ACCOUNT_JSON: JSON.stringify({
    project_id: 'fixture', client_email: 'service@example.test',
    private_key: pair.privateKey.export({ format: 'pem', type: 'pkcs8' }),
  }),
}
// Only expose delivery metadata in this local harness. Advance the Worker's
// clock to exercise real backoff deadlines without altering any outbox rows.
const observe = `
  import * as worker from './index.js'
  export * from './index.js'
  export { default } from './index.js'
  // Drop a marked reply only after the HTTP stub has consumed the request.
  const fetchProvider = globalThis.fetch.bind(globalThis)
  globalThis.fetch = async (...args) => {
    const reply = await fetchProvider(...args)
    if (reply.headers.has('x-fixture-drop')) throw new TypeError('Lost provider reply')
    return reply
  }
  let offset = 0
  globalThis.Date = class extends Date {
    constructor(...args) { super(...(args.length ? args : [Date.now() + offset])) }
  }
  export class DeliveryLimiter {
    constructor(state, env) {
      this.owner = new worker.DeliveryLimiter(state, env)
      this.sql = state.storage.sql
    }
    alarm() { return this.owner.alarm() }
    fetch(req) {
      if (req.url === 'https://local.invalid/quota') {
        return Response.json(this.sql.exec("SELECT count(*) AS n FROM quota_attempts").one().n)
      }
      return this.owner.fetch(req)
    }
  }
  export class SchoolNotifications {
    constructor(state, env) {
      this.owner = new worker.SchoolNotifications(state, env)
      this.sql = state.storage.sql
    }
    alarm() { return this.owner.alarm() }
    fetch(req) {
      const url = new URL(req.url)
      if (url.hostname !== 'local.invalid') return this.owner.fetch(req)
      if (url.pathname === '/advance') {
        offset += Number(url.searchParams.get('ms'))
        return Response.json({})
      }
      const [row] = this.sql.exec(
        "SELECT q.status, q.next_attempt, m.trail FROM notification_outbox q JOIN message_deliveries m ON m.id=q.delivery WHERE m.doc->>'$.announcementId'=?",
        url.searchParams.get('id')
      ).toArray()
      if (!row) return Response.json(null)
      const {job,channels} = JSON.parse(row.trail)
      const push = channels.find(channel => channel.method === 'push')
      return Response.json({
        job:row.status, channel:push?.status, reason:push?.failureReason,
        attempts:push?.attempts.length,
        backoff:row.next_attempt ? Date.parse(row.next_attempt) - Date.parse(job.updatedAt) : null,
      })
    }
  }
`
let tokenStatus = 200
let access = 'fixture-access'
let sendStatus = 200
let signatures = 0
let tokens = 0
let sends = 0
const logs = []
const options = () => convertV4MiniflareOptions({
  handleStructuredLogs: ({ message }) => logs.push(message),
  cf: false, host: '127.0.0.1',
  workers: [{
    name: cfg.name, compatibilityDate: cfg.compatibility_date, bindings,
    ...queueOptions(cfg),
    email: { send_email: [{ name: 'EMAIL' }] },
    modules: [
      { type: 'ESModule', path: resolve(build, 'observe.mjs'), contents: observe },
      { type: 'ESModule', path: resolve(build, 'index.js') },
      { type: 'CompiledWasm', path: resolve(build, 'index_bg.wasm') },
    ],
    durableObjects: Object.fromEntries(cfg.durable_objects.bindings.map(b =>
      [b.name, { className: fixtureClass(b.class_name), useSQLite: true }])),
    outboundService: async req => {
      assert.equal(req.method, 'POST')
      if (req.url === 'https://oauth2.googleapis.com/token') {
        tokens++
        await checkAssertion(req, pair.publicKey, 'service@example.test')
        signatures++
        return Response.json(tokenStatus === 200 ? { access_token: access } : {}, { status: tokenStatus })
      }
      assert.equal(req.url, 'https://fcm.googleapis.com/v1/projects/fixture/messages:send')
      const { message } = await req.json()
      sends++
      assert.ok(req.headers.get('authorization') === 'Bearer fixture-access')
      assert.ok(message.token === 'fixture-device')
      // The provider consumed the full request but its reply was lost.
      if (sendStatus === 'lost') {
        return Response.json({ name: 'projects/fixture/messages/lost' }, { headers: { 'x-fixture-drop': 'yes' } })
      }
      return Response.json({ name: 'projects/fixture/messages/1' }, { status: sendStatus })
    },
  }],
})
const mf = new Miniflare(options())
async function object(binding, target) {
  const ns = await mf.getDurableObjectNamespace(binding)
  return ns.get(ns.idFromName('v1/' + JSON.stringify(target)))
}
async function register(email) {
  const accounts = await object('ACCOUNTS', { account: 'fixture-runner' })
  async function call(action, body, credential = '') {
    const res = await accounts.fetch('https://edaya.internal/dispatch', {
      method: 'POST', body: JSON.stringify({ action, body, credential, ip: 'local' }),
    })
    const result = await res.json()
    assert.ok(result.ok, action)
    return result.ok
  }
  const { delivery: { challenge, code } } = await call('otp/start', { kind: 'email', value: email })
  const { body: { proof } } = await call('otp/verify', { challenge, code })
  const { credential, body: { user: { id } } } = await call('registration/complete', { challenge, proof })
  const { body: { accessToken } } = await call('access-token', { resource: origin }, credential)
  return { id, accessToken }
}
try {
  const staff = await register('staff@example.test')
  const teacher = await register('teacher@example.test')
  const [fixture] = load('testing/backend/fixtures/schools.json')
  fixture.school.ownerSubjectId = 'owner'
  bindings.EDAYA_FIXTURES = JSON.stringify([fixture])
    .replaceAll('"owner"', JSON.stringify(staff.id))
    .replaceAll('"t-account"', JSON.stringify(teacher.id))
  const serviceAccount = bindings.FCM_SERVICE_ACCOUNT_JSON
  bindings.FCM_SERVICE_ACCOUNT_JSON = JSON.stringify({
    ...JSON.parse(serviceAccount), private_key: 'invalid',
  })
  await mf.setOptions(options())
  async function command(name, body, actor = 'staff') {
    const account = actor === 'teacher' ? teacher : staff
    const res = await mf.dispatchFetch(origin + '/core/commands/' + name, {
      method: 'POST', body: JSON.stringify(body),
      headers: {
        'Content-Type': 'application/json', 'X-School-Id': 'eden',
        'X-Actor-Kind': actor, 'X-Actor-Id': actor + '-id', 'X-Academic-Year-Id': 'y1',
        Authorization: 'Bearer ' + account.accessToken,
      },
    })
    assert.equal(res.status, 200, name)
    await res.text()
  }
  const device = { appId: 'teacher', provider: 'fcm', installationId: 'phone' }
  const install = () => command('register-push-device', { ...device, token: 'fixture-device' }, 'teacher')
  await install()
  let owner = await object('SCHOOL_NOTIFICATIONS', { schoolNotifications: 'eden' })
  async function announce(id) {
    await command('create-announcement', { id, schoolId: 'eden', title: 'Trip', content: 'Fixture body' })
    await command('add-target', { announcementId: id, id: 'class-' + id, targetKind: 'class_group', targetId: 'a' })
    await command('publish-announcement', { announcementId: id })
  }
  async function publish(id) {
    signatures = tokens = sends = 0
    await announce(id)
  }
  async function state(id, attempts, waitForCancellation = false) {
    for (let n = 0; n < 200; n++) {
      const row = await (await owner.fetch('https://local.invalid/state?id=' + id)).json()
      if (row?.attempts >= attempts && row.channel !== 'sending' &&
          (!waitForCancellation || row.channel !== 'pending')) return row
      await delay(25)
    }
    assert.fail('No completed attempt for ' + id)
  }
  async function drain(ms) {
    await owner.fetch('https://local.invalid/advance?ms=' + ms)
    const res = await owner.fetch('https://edaya.internal/notifications/recover', { method: 'POST' })
    assert.equal(res.status, 200)
  }

  const permanentFailure = {
    job: 'failed', channel: 'failed', attempts: 1, backoff: null, reason: 'NOTIFY_DELIVERY_FAILED',
  }
  const pending = (attempts, backoff) => ({
    job: 'pending', channel: 'pending', attempts, backoff, reason: 'PROVIDER_TEMPORARY_FAILURE',
  })
  const sent = attempts => ({
    job: 'sent', channel: 'sent', attempts, backoff: null, reason: null,
  })

  await publish('config')
  assert.deepEqual(await state('config', 1), permanentFailure)
  assert.deepEqual([tokens, sends], [0, 0])
  console.log('Malformed service account rejected without HTTP')
  bindings.FCM_SERVICE_ACCOUNT_JSON = serviceAccount
  await mf.setOptions(options())
  owner = await object('SCHOOL_NOTIFICATIONS', { schoolNotifications: 'eden' })
  const limiter = await object('DELIVERY_LIMITERS', { deliveryLimiter: ['push', 'primary'] })
  const quota = async () => (await limiter.fetch('https://local.invalid/quota')).json()
  // Count signed assertions at the provider boundary. Concurrent here means
  // concurrent School requests. The real queue decides when to deliver them.
  for (const [name, count] of [['cold', 1], ['warm', 4], ['concurrent', 4]]) {
    signatures = tokens = sends = 0
    const deliver = async i => {
      const id = name + '-' + i
      await announce(id)
      assert.deepEqual(await state(id, 1), sent(1))
    }
    if (name === 'concurrent') await Promise.all(Array.from({ length: count }, (_, i) => deliver(i)))
    else for (let i = 0; i < count; i++) await deliver(i)
    assert.deepEqual([signatures, tokens, sends], [count, count, count])
    console.log('Rust', name, { signatures, tokens, sends, sent: count })
  }
  tokenStatus = 401
  await publish('credentials')
  assert.deepEqual(await state('credentials', 1), permanentFailure)
  assert.deepEqual([tokens, sends], [1, 0])
  console.log('OAuth 401 rejected the credentials without sending')

  tokenStatus = 503
  const previous = await quota()
  await publish('retry')
  const first = await state('retry', 1)
  assert.deepEqual([tokens, sends], [1, 0])
  assert.deepEqual(first, pending(1, 10000))
  tokenStatus = 200
  await drain(10000)
  assert.deepEqual(await state('retry', 2), sent(2))
  assert.deepEqual([tokens, sends, await quota() - previous], [2, 1, 2])
  console.log('OAuth 503 followed by success reserved two slots and sent once')

  sendStatus = 'lost'
  await publish('lost')
  const uncertain = {
    job: 'failed', channel: 'uncertain', attempts: 1, backoff: null, reason: 'DELIVERY_UNCERTAIN',
  }
  assert.deepEqual(await state('lost', 1), uncertain)
  sendStatus = 200
  await drain(61000)
  assert.deepEqual(await state('lost', 1), uncertain)
  assert.deepEqual([tokens, sends], [1, 1])
  console.log('FCM response loss left the channel uncertain after recovery')

  sendStatus = 429
  await publish('throttled')
  assert.deepEqual(await state('throttled', 1), pending(1, 10000))
  assert.deepEqual([tokens, sends], [1, 1])
  sendStatus = 200
  await drain(10000)
  assert.deepEqual(await state('throttled', 2), sent(2))
  assert.deepEqual([tokens, sends], [2, 2])
  assert.deepEqual(await state('lost', 1), uncertain)
  console.log('FCM 429 retried, the uncertain channel stayed closed')

  tokenStatus = 503
  const reserved = await quota()
  await publish('revoked')
  assert.equal((await state('revoked', 1)).channel, 'pending')
  await command('unregister-push-device', device, 'teacher')
  tokenStatus = 200
  await drain(10000)
  assert.deepEqual(await state('revoked', 1, true), {
    job: 'cancelled', channel: 'cancelled', attempts: 1, backoff: null, reason: 'RECIPIENT_UNAVAILABLE',
  })
  assert.deepEqual([tokens, sends, await quota() - reserved], [1, 0, 1])
  console.log('Revoked device stopped a retry before quota or HTTP')
  await install()

  // Even a 200 response can leave us without a usable credential.
  access = undefined
  await publish('invalid-token')
  for (const [attempts, backoff, nextToken] of [
    [1, 10000, '   '], [2, 100000, 'fixture-access'],
  ]) {
    assert.deepEqual(await state('invalid-token', attempts), pending(attempts, backoff))
    assert.deepEqual([tokens, sends], [attempts, 0])
    access = nextToken
    await drain(backoff)
  }
  assert.deepEqual(await state('invalid-token', 3), sent(3))
  assert.deepEqual([tokens, sends], [3, 1])
  console.log('Unusable OAuth replies made zero sends until a token was available')

  tokenStatus = 503
  const beforeLimit = await quota()
  await publish('limit')
  for (const [attempts, backoff] of [[1, 10000], [2, 100000], [3, 1000000]]) {
    assert.deepEqual(await state('limit', attempts), pending(attempts, backoff))
    assert.deepEqual([tokens, sends], [attempts, 0])
    await drain(backoff)
  }
  const exhausted = { ...permanentFailure, attempts: 4 }
  assert.deepEqual(await state('limit', 4), exhausted)
  tokenStatus = 200
  await drain(10000000)
  assert.deepEqual(await state('limit', 4), exhausted)
  assert.deepEqual(await state('lost', 1), uncertain)
  assert.deepEqual([tokens, sends, await quota() - beforeLimit], [4, 0, 4])
  console.log('Four OAuth failures exhausted the retry budget with no sends')
  assert.ok(!/fixture-device|fixture-access|Fixture body|PRIVATE KEY|assertion=/.test(logs.join('\n')))
} finally {
  await mf.dispose()
}
