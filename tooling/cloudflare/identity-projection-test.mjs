// Observe real Account alarms and intercept Platform replies only in the local entry module.
// No scheduled event, manual alarm, account scan or polling request drives recovery.
import assert from 'node:assert/strict'
import { generateKeyPairSync, randomBytes } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { setTimeout as delay } from 'node:timers/promises'
import { Miniflare, convertV4MiniflareOptions } from 'miniflare'
import { fixtureClass } from './fixture-classes.mjs'

const cfg = JSON.parse(readFileSync('apps/cloudflare/wrangler.staging.jsonc'))
const build = process.argv[2] ?? '.local/worker'
const entry = `
  import * as worker from './index.js'
  export * from './index.js'
  export { default } from './index.js'
  export class Account {
    constructor(state, env) {
      this.owner = new worker.Account(state, env)
      this.env = env
      this.storage = state.storage
    }
    fetch(request) { return this.owner.fetch(request) }
    pending() {
      return this.storage.sql.exec("SELECT doc FROM identity_rows WHERE kind='outbox' ORDER BY rowid")
        .toArray().map(({doc}) => JSON.parse(doc))
    }
    async alarm() {
      const before = this.pending()
      await this.owner.alarm()
      if (before.length) {
        await this.env.REPORT.fetch('https://fixture.invalid/alarm', {
          method: 'POST', body: JSON.stringify({generation: this.env.GENERATION, before, after: this.pending()})
        })
      }
    }
  }
  export class Platform {
    constructor(state, env) {
      this.owner = new worker.Platform(state, env)
      this.env = env
      this.sql = state.storage.sql
    }
    alarm() { return this.owner.alarm() }
    async fetch(request) {
      const {path, body} = await request.clone().json()
      if (path === 'internal-project-revocation') {
        const reply = await this.owner.fetch(request)
        const ids = this.sql.exec('SELECT id FROM platform_audit WHERE resource_id=? ORDER BY id', body.resourceId)
          .toArray().map(row => row.id)
        const control = await this.env.REPORT.fetch('https://fixture.invalid/revocation', {
          method: 'POST', body: JSON.stringify({id: body.id, status: reply.status, ids})
        })
        return control.status === 503 ? control : reply
      }
      if (path !== 'internal-language-copy') return this.owner.fetch(request)
      const reject = this.env.GENERATION === 'original'
      const reply = reject ? new Response(null, {status: 503}) : await this.owner.fetch(request)
      const stored = this.sql.exec('SELECT locale, revision FROM account_languages WHERE subject=?', body.accountId).toArray()
      await this.env.REPORT.fetch('https://fixture.invalid/publish', {
        method: 'POST', body: JSON.stringify({body, status: reply.status, stored})
      })
      return reply
    }
  }
`
const bindings = {
  ...cfg.vars, PAUSE_API: 'false', PAUSE_JOBS: 'false', PAUSE_SCHEDULER: 'false',
  EDAYA_PUBLIC_ORIGIN: 'http://127.0.0.1:9999',
  EDAYA_SIGNING_KEY: generateKeyPairSync('ec', {namedCurve: 'P-256'}).privateKey
    .export({format: 'der', type: 'pkcs8'}).toString('base64url'),
  ACCOUNT_SECURITY_KEYS: JSON.stringify({v1: randomBytes(32).toString('base64')}),
  BETTER_AUTH_SECRET: randomBytes(32).toString('hex'),
  REQUIRE_PRIVILEGED_TOTP: 'false', AUTH_TERMS_MODE: 'off',
}
const languages = []
const revocations = []
const committed = Promise.withResolvers()
const release = Promise.withResolvers()
let alarm = Promise.withResolvers()

// A failed publish or another batch can leave a 30-second alarm pending.
const bounded = promise => Promise.race([promise, delay(50000, null, {ref: false}).then(() => {
  throw Error('Timed out waiting for Account alarm progress')
})])
async function expectAlarm(before, after) {
  const event = await bounded(alarm.promise)
  alarm = Promise.withResolvers()
  assert.deepEqual(event, {generation: 'restart', before, after})
}
async function report(request) {
  const event = await request.json()
  switch (new URL(request.url).pathname) {
    case '/alarm':
      if (event.generation === 'restart') alarm.resolve(event)
      break
    case '/publish':
      languages.push(event)
      if (event.body.version === 2) {
        committed.resolve()
        await bounded(release.promise)
      }
      break
    case '/revocation':
      revocations.push(event)
      // Drop the first response only after the real Platform handler has committed.
      if (revocations.length === 1) return new Response(null, {status: 503})
      break
    default: throw Error('Unexpected fixture event')
  }
  return new Response(null, {status: 204})
}

const options = generation => convertV4MiniflareOptions({
  cf: false, host: '127.0.0.1',
  workers: [{
    name: cfg.name, compatibilityDate: cfg.compatibility_date,
    bindings: {...bindings, GENERATION: generation},
    modules: [
      {type: 'ESModule', path: resolve(build, 'projection.mjs'), contents: entry},
      {type: 'ESModule', path: resolve(build, 'index.js')},
      {type: 'CompiledWasm', path: resolve(build, 'index_bg.wasm')},
    ],
    durableObjects: Object.fromEntries(cfg.durable_objects.bindings.map(b =>
      [b.name, {className: fixtureClass(b.class_name), useSQLite: true}])),
    serviceBindings: {REPORT: report},
    outboundService: () => { throw Error('External requests disabled') },
  }],
})
const mf = new Miniflare(options('original'))
async function account(action, body, credential = '') {
  const ns = await mf.getDurableObjectNamespace('ACCOUNTS')
  const runner = ns.get(ns.idFromName('v1/{"account":"fixture-runner"}'))
  const reply = await runner.fetch('https://edaya.internal/dispatch', {
    method: 'POST', body: JSON.stringify({action, body, credential, ip: '127.0.0.1'}),
  })
  const result = await reply.json()
  assert.ok(result.ok, action)
  return result.ok
}

async function recoverAfterRestart(accountId, credential) {
  const first = {accountId, locale: 'en', version: 1}
  const result = await mf.dispatchFetch('http://127.0.0.1/auth/edaya/notification-language/select', {
    method: 'POST', headers: {authorization: 'Bearer ' + credential, 'content-type': 'application/json'},
    body: JSON.stringify({locale: first.locale}),
  })
  assert.equal(result.status, 200)
  assert.deepEqual(await result.json(), {locale: 'en'})
  assert.deepEqual(languages[0], {body: first, status: 503, stored: []})
  await mf.setOptions(options('restart'))
  await expectAlarm([first], [])
  // The original alarm can also fire while Miniflare reloads.
  for (const failure of languages.slice(0, -1)) {
    assert.deepEqual(failure, {body: first, status: 503, stored: []})
  }
  assert.deepEqual(languages.at(-1), {body: first, status: 200, stored: [{locale: 'en', revision: 1}]})
  languages.length = 0
  console.log('Account alarm after restart, language v1, 503 -> 200, pending 1 -> 0')
}

async function acknowledgeOlderLanguage(accountId, credential) {
  // Dispatch commits the Identity change without the HTTP handler's immediate publication.
  const second = {accountId, locale: 'fr', version: 2}
  const third = {accountId, locale: 'en', version: 3}
  await account('notification-language/select', {locale: second.locale}, credential)
  await bounded(committed.promise)
  try {
    await account('notification-language/select', {locale: third.locale}, credential)
  } finally {
    release.resolve()
  }
  await expectAlarm([second], [third])
  await expectAlarm([third], [])
  assert.deepEqual(languages, [
    {body: second, status: 200, stored: [{locale: 'fr', revision: 2}]},
    {body: third, status: 200, stored: [{locale: 'en', revision: 3}]},
  ])
  console.log('Account alarms, language v2 acknowledged over v3, pending 1 -> 1 -> 0')
}

async function drainBacklog() {
  // Commit a backlog in one validated owner write, keeping setup independent of alarm timing.
  const target = {account: 'backlog'}
  const events = Array.from({length: 13}, (_, i) => ({
    id: 'rev-' + String(i + 1).padStart(2, '0'), actorId: 'admin', resourceId: target.account,
    reason: 'fixture', createdAt: '2026-01-01T12:00:00.000Z',
  }))
  const updates = events.map(event => [['outbox', event.id], event, 0])
  const request = {identity: {write: {reads: [], updates}}}
  const ns = await mf.getDurableObjectNamespace('ACCOUNTS')
  const owner = ns.get(ns.idFromName('v1/' + JSON.stringify(target)))
  const queued = await owner.fetch('https://edaya.internal/partition', {
    method: 'POST', body: JSON.stringify({version: 1, target, request}),
  })
  assert.equal(queued.status, 200)
  assert.deepEqual(await queued.json(), {value: true})
  const remaining = [events[0], events[12]]
  await expectAlarm(events, remaining)
  const ids = events.map(event => event.id)
  assert.deepEqual(revocations.map(p => p.id), ids.slice(0, 12))
  assert.deepEqual(revocations.at(-1).ids, ids.slice(0, 12))
  await expectAlarm(remaining, [])
  assert.deepEqual(revocations.slice(12).map(p => p.id), ['rev-01', 'rev-13'])
  assert.ok(revocations.every(p => p.status === 200))
  assert.deepEqual(revocations.at(-1).ids, ids)
  console.log('Account alarms, rev-01 reply lost, pending 13 -> 2 -> 0, 14 deliveries, 13 audit entries')
}

try {
  const {delivery: {challenge, code}} = await account('otp/start', {kind: 'email', value: 'test@example.test'})
  const {body: {proof}} = await account('otp/verify', {challenge, code})
  const {credential, body: {user: {id}}} = await account('registration/complete', {challenge, proof})
  await recoverAfterRestart(id, credential)
  await acknowledgeOlderLanguage(id, credential)
  await drainBacklog()
} finally {
  await mf.dispose()
}
