// Transport for testing/application/tests/behavior.rs. One process owns one
// isolated Worker, including its bindings, accounts and SQLite-backed objects.
import { generateKeyPairSync, randomBytes, randomUUID } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { createInterface } from 'node:readline'
import { Miniflare, Response, convertV4MiniflareOptions } from 'miniflare'
import { fixtureClass } from './fixture-classes.mjs'
import { queueOptions } from './queues.mjs'

// stdout is reserved for the line-delimited reply protocol.
console.log = console.info = console.error
const cfg = JSON.parse(readFileSync('apps/cloudflare/wrangler.staging.jsonc'))
const build = process.argv[2]
const origin = 'http://127.0.0.1:9999'
const bindings = {
  ...cfg.vars, PAUSE_API: 'false', PAUSE_SCHEDULER: 'false',
  EDAYA_PUBLIC_ORIGIN: origin,
  EDAYA_SIGNING_KEY: generateKeyPairSync('ec', { namedCurve: 'P-256' })
    .privateKey.export({ format: 'der', type: 'pkcs8' }).toString('base64url'),
  ACCOUNT_SECURITY_KEYS: JSON.stringify({ v1: randomBytes(32).toString('base64') }),
  BETTER_AUTH_SECRET: randomBytes(32).toString('hex'),
  EDAYA_INVITATION_SECRET: randomBytes(32).toString('hex'),
  EDAYA_FILE_SECRET: randomBytes(32).toString('hex'),
  REQUIRE_PRIVILEGED_TOTP: 'false',
  ALLOW_PUBLIC_ACCOUNT_REGISTRATION: 'true',
  AUTH_TERMS_MODE: 'off',
  // Compare committed commands independently of asynchronous mail and rendering.
  PAUSE_JOBS: 'true',
}
// Only this local entry module can interrupt a successful call or install
// the fixed SQL trigger. Nothing is added to the deployable Worker.
const trigger = readFileSync('testing/application/fixtures/reject-second-document.sql', 'utf8')
const faultAdapter = `
  import * as worker from './index.js'
  export * from './index.js'
  export { default } from './index.js'
  export class School {
    constructor(state, env) {
      this.school = new worker.School(state, env)
      this.sql = state.storage.sql
      this.fault = env.BEHAVIOR_FAULT
    }
    async fetch(request) {
      const path = new URL(request.url).pathname
      if (path === '/behavior-trigger') {
        const enabled = await request.json()
        this.sql.exec(enabled ? ${JSON.stringify(trigger)} : 'DROP TRIGGER reject_second_document')
        return new Response(null, { status: 204 })
      }
      const setup = path === '/dispatch' && (await request.clone().json()).path === 'internal-provision'
      const reply = await this.school.fetch(request)
      if (setup && reply.ok && (await this.fault.fetch('https://fixture.invalid/committed')).status === 503) {
        await reply.text()
        return Response.json({ message: 'Simulated lost reply' }, { status: 503 })
      }
      return reply
    }
    alarm() { return this.school.alarm() }
  }
`
let offset = 0
let loseReply = false
const options = () => convertV4MiniflareOptions({
  cf: false, host: '127.0.0.1',
  workers: [{
    name: cfg.name, compatibilityDate: cfg.compatibility_date, bindings,
    modules: [
      { type: 'ESModule', path: resolve(build, 'behavior-entry.mjs'), contents: faultAdapter },
      { type: 'ESModule', path: resolve(build, 'index.js') },
      { type: 'CompiledWasm', path: resolve(build, 'index_bg.wasm') },
    ],
    durableObjects: Object.fromEntries(cfg.durable_objects.bindings.map(b =>
      [b.name, { className: fixtureClass(b.class_name), useSQLite: true }])),
    r2Buckets: ['FILES'],
    queueProducers: queueOptions(cfg).queueProducers,
    serviceBindings: {
      BEHAVIOR_FAULT: () => {
        const status = loseReply ? 503 : 204
        loseReply = false
        return new Response(null, { status })
      },
      TEST_TRANSPORT: async request => {
        if (new URL(request.url).pathname === '/controls') return Response.json({ subjects: [], offset })
        throw Error('Unexpected provider call: ' + request.url)
      },
    },
    outboundService: () => { throw Error('External requests disabled') },
  }],
})

let mf, owner, teacher, invitation
async function rpc(binding, key, command) {
  const ns = await mf.getDurableObjectNamespace(binding)
  const stub = ns.get(ns.idFromName('v1/' + JSON.stringify(key)))
  const response = await stub.fetch('https://edaya.internal/dispatch', {
    method: 'POST', body: JSON.stringify(command),
  })
  return { status: response.status, body: await response.json() }
}
async function account(action, body, credential = '') {
  const reply = await rpc('ACCOUNTS', { account: 'fixture-runner' },
    { action, body, credential, ip: '127.0.0.1' })
  if (reply.status !== 200 || !reply.body.ok) throw Error('Identity fixture failed: ' + action)
  return reply.body.ok
}
async function register(email) {
  const { delivery: { challenge, code } } = await account('otp/start', { kind: 'email', value: email })
  const { body: { proof } } = await account('otp/verify', { challenge, code })
  const { credential, body: { user: { id } } } = await account('registration/complete', { challenge, proof })
  const { body: { accessToken } } = await account('access-token', { resource: origin }, credential)
  return { id, accessToken }
}
async function prepare({ school, platform }) {
  bindings.EDAYA_PLATFORM_FIXTURES = JSON.stringify(platform)
  mf = new Miniflare(options())
  owner = await register('creator@example.test')
  teacher = await register('teacher@example.test')
  bindings.EDAYA_FIXTURES = JSON.stringify([school])
    .replaceAll('"owner"', JSON.stringify(owner.id))
    .replaceAll('"t-account"', JSON.stringify(teacher.id))
  await mf.setOptions(options())
}

const platform = (subject, path, body) => rpc('PLATFORM', 'platform', {
  principal: { subject, assurance: 'verified' }, method: 'POST', path, body,
})
async function acceptedInvitation() {
  if (invitation) return invitation
  const issue = await platform('auditor', '/core/platform/creation-invitations/issue', {
    email: 'creator@example.test', requestId: randomUUID(), locale: 'en',
  })
  if (issue.status !== 200) throw Error('Issue fixture invitation: ' + JSON.stringify(issue))
  const accepted = await platform('admin', 'internal-claim-accept', {
    id: issue.body.id, requestId: randomUUID(), subjectId: owner.id, version: 1,
  })
  if (accepted.status !== 200) throw Error('Accept fixture invitation: ' + JSON.stringify(accepted))
  invitation = issue.body.id
  return invitation
}

async function execute({ concurrent, upload, advance, account: call, init, restart, loseSetupReply, failSecond, path, role, body }) {
  if (concurrent) return Promise.all(concurrent.map(body => execute({ role, path, body })))
  if (init) {
    await prepare(init)
    return { ready: true }
  }
  if (advance) {
    offset += advance
    return { ready: true }
  }
  if (call) {
    const result = await rpc('ACCOUNTS', { account: 'fixture-runner' }, call)
    if (result.status !== 200) throw Error('Account transport failure ' + result.status)
    return result.body
  }
  if (upload) {
    const response = await mf.dispatchFetch(upload.url, {
      method: 'PUT', headers: upload.headers, body: Uint8Array.from(upload.bytes),
    })
    return { status: response.status, body: await response.text() }
  }
  if (loseSetupReply) {
    loseReply = true
    return { ready: true }
  }
  if (failSecond !== undefined) {
    const ns = await mf.getDurableObjectNamespace('SCHOOLS')
    const stub = ns.get(ns.idFromName('v1/{"school":"eden"}'))
    const res = await stub.fetch('https://edaya.internal/behavior-trigger', {
      method: 'POST', body: JSON.stringify(failSecond),
    })
    if (res.status !== 204) throw Error('Could not configure document storage failure')
    return { ready: true }
  }
  if (restart) {
    // Recreate the isolates, retaining the storage owned by this Miniflare.
    await mf.setOptions(options())
    return { ready: true }
  }
  if (path.startsWith('platform/creation-invitations/')) return platform('auditor', '/core/' + path, body)
  if (path.startsWith('internal-')) return platform('auditor', path, body)
  if (path === 'platform/schools/update') return platform('admin', '/core/' + path, body)
  const headers = {
    'Content-Type': 'application/json',
    Authorization: 'Bearer ' + (role === 'Teacher' ? teacher : owner).accessToken,
  }
  if (path === 'onboarding/provision') {
    body.creationInvitationId = await acceptedInvitation()
  } else {
    const [kind, id, year] = {
      Staff: ['staff', 'staff-id'],
      NextYear: ['staff', 'staff-id', 'y2'],
      Teacher: ['teacher', 'teacher-id', 'y1'],
      Guardian: ['guardian', 'guardian-id'],
    }[role]
    headers['X-School-Id'] = 'eden'
    headers['X-Actor-Id'] = id
    headers['X-Actor-Kind'] = kind
    if (year) headers['X-Academic-Year-Id'] = year
  }
  const response = await mf.dispatchFetch(origin + '/core/' + path, {
    method: 'POST', headers, body: JSON.stringify(body),
  })
  return { status: response.status, body: await response.json() }
}

try {
  const lines = createInterface({ input: process.stdin, terminal: false })
  for await (const line of lines) {
    const request = JSON.parse(line)
    const operation = request.path ?? Object.keys(request)[0]
    // A cold start or reload also waits for workerd to initialize.
    const limit = request.init || request.restart ? 90000 : 30000
    const timer = setTimeout(() => {
      console.error(`Miniflare timed out during ${operation} after ${limit} ms`)
      process.exit(1)
    }, limit)
    try {
      const result = await execute(request)
      process.stdout.write(JSON.stringify(result) + '\n')
    } finally {
      clearTimeout(timer)
    }
  }
} finally {
  await mf?.dispose()
}
