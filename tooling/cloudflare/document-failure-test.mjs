// Issue a document through the public API with a simulated BROWSER binding.
// Other suites replace the renderer before it reaches the binding.
import { fixtureClass } from './fixture-classes.mjs'
import assert from 'node:assert/strict'
import { generateKeyPairSync, randomBytes, randomUUID } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { setTimeout as delay } from 'node:timers/promises'
import { Miniflare, convertV4MiniflareOptions } from 'miniflare'
import { queueOptions } from './queues.mjs'

const load = (path) => JSON.parse(readFileSync(path))
const cfg = load('apps/cloudflare/wrangler.staging.jsonc')
const build = process.argv[2] ?? '.local/worker'
const origin = 'http://127.0.0.1:9999'
const classes = cfg.durable_objects.bindings.map((b) => [b.name, fixtureClass(b.class_name)])
const pdf = '%PDF-1.4\n%synthetic enrollment record\n%%EOF'

// The document ID selects the simulated answer. It is not a document fact.
const answers = `
  export async function answer(mode, action, options) {
    if (action !== 'pdf' || !options.html || options.pdfOptions.format !== 'a4')
      throw Error('Unexpected browser request')
    if (mode === 'limited')
      return Response.json(
        {success:false,errors:[{code:2001,message:'Rate limit exceeded'}]},{status:429})
    // The service repeats the options it received beside its own message.
    if (mode === 'options')
      return Response.json(
        {errors:[{code:2002,message:'Bad CSS'}],request:{gotoOptions:{timeout:30000}}},{status:400})
    // Send part of an error and never finish it.
    if (mode === 'stalled')
      return new Response(new ReadableStream({start(c) {
        c.enqueue(new TextEncoder().encode('Rate limit exceeded'))
      }}),{status:500})
    if (mode === 'thrown') throw Error('Unable to create new browser')
    if (mode === 'private') throw Error('Cannot print ' + options.html.replace(/<[^>]*>/g, ' '))
    // Quote part of the name, as a parser does when it reports its position.
    const at = options.html.indexOf('phyrine')
    const quote = options.html.slice(at, at + 12)
    if (mode === 'quoted') throw Error('Unexpected token, "' + quote + '" is not valid')
    if (mode === 'refused')
      return Response.json({success:false,errors:[{code:7,message:'Bad text ' + quote}]},{status:422})
    if (mode === 'mixed') throw Error('Rate limit exceeded for ' + quote)
    if (mode === 'invalid') return new Response('not a document')
    return new Response(${JSON.stringify(pdf)},{headers:{'Content-Type':'application/pdf'}})
  }
`
// Durable Objects receive the environment directly, so substitute it there.
const entry = `
  import * as worker from './index.js'
  import { answer } from './answers.mjs'
  export * from './index.js'
  export { default } from './index.js'
  const wrap = name => class {
    constructor(state, env) {
      const direct = {
        missing: undefined,
        method: {},
        throws: {quickAction() { throw Error('Rate limit exceeded') }},
      }
      const local = env.BINDING in direct ? direct[env.BINDING] : {quickAction: async (...args) => answer(await (await env.MODE.fetch('https://local.invalid')).text(), ...args)}
      this.receiver = new worker[name](state, env.BINDING === 'rpc' ? env : {...env, BROWSER: local})
    }
    fetch(request) { return this.receiver.fetch(request) }
    alarm() { return this.receiver.alarm() }
  }
  ${classes.map(([, name]) => `export const ${name} = wrap('${name}')`).join('\n')}
`
const remote = `
  import { WorkerEntrypoint } from 'cloudflare:workers'
  import { answer } from './answers.mjs'
  export class Browser extends WorkerEntrypoint {
    async quickAction(...args) {
      return answer(await (await this.env.MODE.fetch('https://local.invalid')).text(), ...args)
    }
  }
  export default { fetch() { return new Response(null, {status: 404}) } }
`
let mode = 'ready'
const MODE = () => new Response(mode)
const logs = []
const bindings = {
  ...cfg.vars,
  PAUSE_API: 'false',
  PAUSE_SCHEDULER: 'false',
  PAUSE_JOBS: 'false',
  EDAYA_PUBLIC_ORIGIN: origin,
  EDAYA_SIGNING_KEY: generateKeyPairSync('ec', { namedCurve: 'P-256' })
    .privateKey.export({ format: 'der', type: 'pkcs8' })
    .toString('base64url'),
  ACCOUNT_SECURITY_KEYS: JSON.stringify({ v1: randomBytes(32).toString('base64') }),
  BETTER_AUTH_SECRET: randomBytes(32).toString('hex'),
  EDAYA_INVITATION_SECRET: randomBytes(32).toString('hex'),
  EDAYA_FILE_SECRET: randomBytes(32).toString('hex'),
  REQUIRE_PRIVILEGED_TOTP: 'false',
  ALLOW_PUBLIC_ACCOUNT_REGISTRATION: 'true',
  AUTH_TERMS_MODE: 'off',
  EDAYA_PLATFORM_FIXTURES: JSON.stringify(load('testing/backend/fixtures/platform.json')),
}
const module = (path, contents) => ({ type: 'ESModule', path: resolve(build, path), contents })
const outboundService = () => {
  throw Error('Unexpected external request')
}
const options = (binding) =>
  convertV4MiniflareOptions({
    cf: false,
    host: '127.0.0.1',
    handleStructuredLogs: ({ message }) => logs.push(message),
    workers: [
      {
        name: cfg.name,
        compatibilityDate: cfg.compatibility_date,
        bindings: { ...bindings, BINDING: binding },
        serviceBindings: {
          MODE,
          ...(binding === 'rpc' ? { BROWSER: { name: 'browser', entrypoint: 'Browser' } } : {}),
        },
        r2Buckets: ['FILES'],
        queueProducers: queueOptions(cfg).queueProducers,
        modules: [
          module('entry.mjs', entry),
          module('answers.mjs', answers),
          { type: 'ESModule', path: resolve(build, 'index.js') },
          { type: 'CompiledWasm', path: resolve(build, 'index_bg.wasm') },
        ],
        durableObjects: Object.fromEntries(
          classes.map(([name, className]) => [name, { className, useSQLite: true }]),
        ),
        outboundService,
      },
      {
        name: 'browser',
        compatibilityDate: cfg.compatibility_date,
        serviceBindings: { MODE },
        modules: [module('browser.mjs', remote), module('answers.mjs', answers)],
        outboundService,
      },
    ],
  })
const mf = new Miniflare(options('local'))
const account = async (action, body, credential = '') => {
  const ns = await mf.getDurableObjectNamespace('ACCOUNTS')
  const response = await ns
    .get(ns.idFromName('v1/{"account":"fixture-runner"}'))
    .fetch('https://edaya.internal/dispatch', {
      method: 'POST',
      body: JSON.stringify({ action, body, credential, ip: 'local' }),
    })
  const result = await response.json()
  assert.ok(result.ok, action + ' ' + result.error)
  return result.ok
}
try {
  const {
    delivery: { challenge, code },
  } = await account('otp/start', { kind: 'email', value: 'staff@example.test' })
  const {
    body: { proof },
  } = await account('otp/verify', { challenge, code })
  const {
    credential,
    body: { user },
  } = await account('registration/complete', { challenge, proof })
  const {
    body: { accessToken },
  } = await account('access-token', { resource: origin }, credential)

  const [fixture] = load('testing/backend/fixtures/schools.json')
  const student = fixture.students.find((row) => row.id === 's1')
  Object.assign(student, { firstName: 'Zéphyrine', lastName: 'Fictive' })
  bindings.EDAYA_FIXTURES = JSON.stringify([fixture]).replaceAll('"owner"', JSON.stringify(user.id))
  const ok = async (path, body) => {
    const response = await mf.dispatchFetch(origin + '/core/' + path, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        'X-School-Id': 'eden',
        'X-Actor-Kind': 'staff',
        'X-Actor-Id': 'staff-id',
        Authorization: 'Bearer ' + accessToken,
      },
      body: JSON.stringify(body),
    })
    const data = await response.json()
    assert.equal(response.status, 200, path + ' ' + JSON.stringify(data))
    return data
  }
  const issue = async (id, answer) => {
    mode = answer
    logs.length = 0
    await ok('commands/request-document-issuance', {
      id,
      locale: 'fr',
      requestId: randomUUID(),
      sourceId: 'enrolled',
      templateKey: 'enrollment-record.v1',
    })
    for (let n = 0; n < 100; n++) {
      const document = await ok('queries/get-document-issuance', { id })
      if (!['requested', 'rendering'].includes(document.status)) {
        // Structured logs arrive separately from the API response.
        for (let m = 0; m < 100 && document.status === 'failed' && !failures().length; m++)
          await delay(50)
        return document
      }
      await delay(50)
    }
    throw Error('Timed out waiting for ' + id)
  }
  const failures = () => logs.filter((line) => line.includes('document.render_failed'))
  const prefix = 'document.render_failed template=enrollment-record.v1 step='
  const fails = async (id, answer, expected) => {
    const document = await issue(id, answer)
    assert.equal(document.status, 'failed', id)
    assert.equal(document.failureCode, 'DOCUMENT_RENDER_UNAVAILABLE', id)
    assert.deepEqual(failures(), [prefix + expected], id)
    assert.doesNotMatch(logs.join('\n'), /phyrine|fict|<p>/i, id)
  }

  await mf.setOptions(options('local'))
  await ok('commands/enroll-student', {
    id: 'enrolled',
    studentId: 's1',
    classGroupId: 'a',
    enrolledAt: '2026-09-01T00:00:00Z',
  })
  // A local binding returns a Promise. An RPC binding returns a thenable that
  // is not an instance of Promise. Both must behave the same way.
  for (const binding of ['local', 'rpc']) {
    await mf.setOptions(options(binding))
    const kind = binding + '-'
    for (const [answer, expected] of [
      ['limited', 'response status=429 codes=[2001] reason="Rate limit exceeded"'],
      ['options', 'response status=400 codes=[2002] reason="unrecognized"'],
      ['stalled', 'response status=500'],
      ['thrown', 'render reason="Unable to create new browser"'],
      ['private', 'render reason="unrecognized"'],
      ['quoted', 'render reason="unrecognized"'],
      ['refused', 'response status=422 codes=[7] reason="unrecognized"'],
      ['mixed', 'render reason="Rate limit exceeded"'],
      ['invalid', 'signature'],
    ]) {
      await fails(kind + answer, answer, expected)
    }
    const id = kind + 'ready'
    const document = await issue(id, 'ready')
    assert.equal(document.status, 'ready', JSON.stringify([document, failures()]))
    assert.deepEqual(failures(), [])
    const { downloadUrl } = await ok('queries/grant-document-download', { id })
    assert.equal(await (await mf.dispatchFetch(downloadUrl)).text(), pdf)
  }
  for (const [binding, expected] of [
    ['missing', 'call reason="Browser binding missing"'],
    ['method', 'call reason="Browser method missing"'],
    ['throws', 'call reason="Rate limit exceeded"'],
  ]) {
    await mf.setOptions(options(binding))
    await fails(binding, 'ready', expected)
  }
  console.log('PDF rendering and private-safe failure logs passed for local and RPC bindings')
} finally {
  await mf.dispose()
}
