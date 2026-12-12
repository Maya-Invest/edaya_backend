// Disposable local-only Worker for the real web and mobile client suites.
// No live credentials, backend service bindings or network provider calls.
import { randomBytes } from 'node:crypto'
import { appendFileSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { resolve } from 'node:path'
import { pathToFileURL } from 'node:url'
import {
  convertV4MiniflareOptions,
  Miniflare,
  Response as LocalResponse,
} from 'miniflare'

process.umask(0o077)
const [label, port] = process.argv.slice(2)
if (!/^[a-z0-9_-]+$/.test(label) || !/^\d{4,5}$/.test(port))
  throw Error('Expected suite and local port')
const base = resolve(
  (label === 'bench-rust' && process.env.EDAYA_BENCH_SCRATCH) ||
    '.local/app-integration',
)
const build = resolve(process.env.EDAYA_CLIENT_BUILD ?? '.local/worker')
const dir = resolve(base, label)
mkdirSync(dir, { recursive: true })
const file = (name) => resolve(dir, name)
const read = (path) => readFileSync(path, 'utf8')
const parse = (path) => JSON.parse(read(path))
for (const [name, value] of Object.entries({
  'otp.jsonl': '',
  clock: '0',
  'subjects.json': '[]',
  'requests.log': '',
}))
  writeFileSync(file(name), value)
const manual = label === 'local-demo' && process.argv.includes('--demo-ci')
const origin = 'http://' + (manual ? 'localhost' : '127.0.0.1') + ':' + port
const hosts = new Set([new URL(origin).host])
if (manual) {
  hosts.add('127.0.0.1:' + port)
  hosts.add('10.0.2.2:' + port)
}
const web = manual
  ? 'http://localhost:5173'
  : 'http://127.0.0.1:' + (label === 'admin' ? 14177 : 14173)
const allowed = [14173, 14174, 14176, 14177, 4173, 5173, 8787]
  .flatMap((p) => ['http://127.0.0.1:' + p, 'http://localhost:' + p])
  .concat(origin)
const cfg = parse('wrangler.staging.jsonc')
const random = () => randomBytes(48).toString('hex')
const deliveries = new Map(),
  invitations = new Map()
let browser,
  adminMfa = false
const transport = async (request) => {
  const path = new URL(request.url).pathname
  if (path === '/controls')
    return LocalResponse.json({
      subjects: parse(file('subjects.json')),
      adminMfa,
      offset: Number(read(file('clock'))),
    })
  const data = await request.json()
  if (path === '/pdf') {
    const { chromium } = await import(
      pathToFileURL(
        resolve(
          process.env.EDAYA_FRONTEND_ROOT ?? '../edaya_frontend',
          'apps/webapp/node_modules/playwright/index.mjs',
        ),
      )
    )
    browser ??= await chromium.launch()
    const page = await browser.newPage()
    try {
      await page.route('**/*', (route) => route.abort())
      await page.setContent(data.html)
      return new LocalResponse(await page.pdf(data.pdfOptions), {
        headers: { 'content-type': 'application/pdf' },
      })
    } finally {
      await page.close()
    }
  }
  if (path === '/code') {
    const row = {
      ...data,
      channel: data.channel ?? (data.kind === 'email' ? 'email' : 'whatsapp'),
      deliveredAt: Date.now(),
    }
    deliveries.set(row.challenge, row)
    appendFileSync(file('otp.jsonl'), JSON.stringify(row) + '\n')
  } else if (path === '/invite') {
    const { kind, actorKind, token } = data
    const role =
      actorKind ??
      (kind === 'ownership-transfer' ? 'school-ownership' : 'school-creation')
    const destination = data.email ?? data.destination
    const inviteUrl =
      web + '/invite/' + role + '/' + (actorKind ? '' : 'link#token=') + token
    invitations.set(destination, { token, kind })
    appendFileSync(
      file('otp.jsonl'),
      JSON.stringify({
        destination,
        channel: 'invitation_email',
        role,
        inviteUrl,
        token,
        deliveredAt: Date.now(),
      }) + '\n',
    )
  } else if (path !== '/deliver')
    throw Error('Unexpected test transport request')
  return LocalResponse.json({})
}
const bindings = {
  ...cfg.vars,
  EDAYA_PUBLIC_ORIGIN: origin,
  API_ORIGIN: origin,
  EDAYA_ISSUER: origin,
  EDAYA_AUDIENCE: origin,
  EDAYA_ORIGINS: allowed.join(','),
  TRUSTED_ORIGINS: allowed.join(','),
  WEBAPP_ORIGIN: web,
  PLATFORM_BOOTSTRAP_EMAILS:
    label === 'admin' ? 'admin@edaya.test' : 'fixture-admin@edaya.test',
  REQUIRE_PRIVILEGED_TOTP: 'false',
  AUTH_TERMS_MODE: 'off',
  ALLOW_PUBLIC_SCHOOL_REGISTRATION: 'false',
  BETTER_AUTH_SECRET: random(),
  EDAYA_FILE_SECRET: random(),
  EDAYA_INVITATION_SECRET: random(),
  ACCOUNT_SECURITY_KEYS: JSON.stringify({
    v1: randomBytes(32).toString('base64'),
  }),
}
if (label === 'admin') {
  const {
    settings,
    schools: [example],
  } = parse('tests/platform.json')
  const id = 'browser-school',
    name = 'Browser School',
    ownerSubjectId = 'fixture-owner'
  const school = {
    id,
    name,
    shortName: 'BROWSER',
    ownerSubjectId,
    financeCurrency: 'USD',
    timeZone: 'UTC',
    createdAt: new Date().toISOString(),
  }
  const tenant = {
    ...example,
    ...school,
    policy: { ...example.policy, organizationId: null },
  }
  const at = school.createdAt
  const deliveries = [
    {
      message: {
        id: 'browser-delivery',
        schoolId: id,
        subjectId: 'browser-recipient',
        recipientKind: 'staff',
        recipientId: 'browser-staff',
        eventKey: 'incident.recorded',
        sourceKey: 'browser:delivery',
        title: 'Browser notification',
        body: 'Fixture notification',
        status: 'sent',
        sentAt: at,
        createdAt: at,
        updatedAt: at,
      },
    },
  ]
  bindings.EDAYA_PLATFORM_FIXTURES = JSON.stringify({
    settings,
    operators: [],
    schools: [tenant],
    organizations: [],
    deliveries,
  })
  bindings.EDAYA_FIXTURES = JSON.stringify([
    { school, years: [], profiles: [], classes: [], students: [], deliveries },
  ])
}
const options = () =>
  convertV4MiniflareOptions({
    cf: false,
    host: '127.0.0.1',
    workers: [
      {
        name: cfg.name,
        compatibilityDate: cfg.compatibility_date,
        modules: [
          { type: 'ESModule', path: resolve(build, 'index.js') },
          { type: 'CompiledWasm', path: resolve(build, 'index_bg.wasm') },
        ],
        durableObjects: Object.fromEntries(
          cfg.durable_objects.bindings.map((b) => [
            b.name,
            {
              className: b.class_name,
              useSQLite: true,
              ...(bindings.EDAYA_FIXTURES && b.class_name === 'Platform'
                ? { unsafeUniqueKey: 'demo-platform' }
                : {}),
            },
          ]),
        ),
        r2Buckets: ['FILES'],
        bindings,
        serviceBindings: { TEST_TRANSPORT: transport },
        outboundService: () => {
          throw Error('Blocked external request')
        },
      },
    ],
  })
const mf = new Miniflare(options())
let local = (await mf.ready).origin
if (process.argv.includes('--demo-ci')) {
  const signup = async (value) => {
    async function auth(action, body) {
      const response = await fetch(local + '/auth/edaya/' + action, {
        method: 'POST',
        headers: { origin: web, 'content-type': 'application/json' },
        body: JSON.stringify(body),
      })
      if (!response.ok) throw Error(action + ' HTTP ' + response.status)
      return response.json()
    }
    const { challenge } = await auth('otp/start', { kind: 'email', value })
    const { proof } = await auth('otp/verify', {
      challenge,
      code: deliveries.get(challenge).code,
    })
    const registration = await auth('registration/complete', {
      challenge,
      proof,
    })
    if (!registration.user?.id) throw Error('Demo account registration failed')
    return registration.user.id
  }
  const { seed } = await import('./client-school.mjs')
  const { schools, platform, objects } = await seed(
    parse('tests/demo-ci.json'),
    signup,
  )
  bindings.EDAYA_FIXTURES = JSON.stringify(schools)
  bindings.EDAYA_PLATFORM_FIXTURES = JSON.stringify(platform)
  const seeded = options()
  await mf.setOptions(seeded)
  local = (await mf.ready).origin
  const bucket = await mf.getR2Bucket('FILES', cfg.name)
  for (const { key, bytes, contentType } of objects)
    await bucket.put(key, bytes, { httpMetadata: { contentType } })
  deliveries.clear()
  writeFileSync(file('otp.jsonl'), '')
}
if (new URL(local).hostname !== '127.0.0.1') throw Error('Loopback required')
const worker = await mf.getWorker(cfg.name)
const schedulerIntervalMs = 1000
let draining
function drain() {
  draining ??= worker.scheduled({ cron: '* * * * *' }).finally(() => {
    draining = null
  })
  return draining
}
// Admin explicitly requests a mail drain from its test mailbox. Avoid
// injecting scheduled events mid-edit while that client holds a revision.
const interval =
  label === 'admin'
    ? undefined
    : setInterval(
        () => drain().catch(() => console.error('Scheduler error')),
        schedulerIntervalMs,
      )
const server = createServer(async (req, res) => {
  try {
    const path = req.url.split('?')[0]
    if (!path.startsWith('/') || path.startsWith('//')) {
      res.writeHead(400).end()
      return
    }
    if (!hosts.has(req.headers.host)) {
      res.writeHead(403).end()
      return
    }
    const chunks = []
    for await (const chunk of req) chunks.push(chunk)
    let body = chunks.length ? Buffer.concat(chunks) : undefined
    // All loopback aliases point at one local issuer. Keep its audience fixed.
    if (manual && path === '/auth/edaya/access-token' && body) {
      const data = JSON.parse(body)
      if ([...hosts].some((host) => data.resource === 'http://' + host))
        body = Buffer.from(JSON.stringify({ ...data, resource: origin }))
    }
    const headers = { ...req.headers, 'accept-encoding': 'identity' }
    for (const h of [
      'host',
      'connection',
      'content-length',
      'transfer-encoding',
    ])
      delete headers[h]
    if (
      req.method !== 'OPTIONS' &&
      (path.startsWith('/auth/edaya/testing/') ||
        path.startsWith('/__fixture/'))
    ) {
      if (headers.origin) {
        if (!allowed.includes(headers.origin)) {
          res.writeHead(403).end()
          return
        }
        res.setHeader('Access-Control-Allow-Origin', headers.origin)
        res.setHeader('Access-Control-Allow-Credentials', 'true')
      }
      const send = (data, status = 200) =>
        res
          .writeHead(status, {
            'Content-Type': 'application/json',
            'Cache-Control': 'no-store',
          })
          .end(JSON.stringify(data))
      if (path === '/auth/edaya/testing/capabilities')
        return send({ otpAccess: true })
      if (path === '/auth/edaya/testing/otp') {
        const { challenge } = JSON.parse(body)
        const captured = deliveries.get(challenge)
        if (captured) {
          const check = await fetch(local + '/auth/edaya/otp/status', {
            method: 'POST',
            headers,
            body,
          })
          const state = await check.json()
          if (
            state.lifecycle === 'pending' &&
            captured.channel === state.channel
          )
            return send({
              challenge,
              otp: captured.code,
              channel: state.channel,
              expiresAt: state.expiresAt,
            })
        }
      }
      if (path === '/__fixture/invitation-mail') {
        await drain()
        return send(invitations.get(JSON.parse(body).email) ?? null)
      }
      if (path === '/__fixture/require-mfa') {
        adminMfa = true
        return send({ enabled: true })
      }
      return send({ code: 'not_found' }, 404)
    }
    const target = new URL(local + req.url)
    if (target.origin !== local) {
      res.writeHead(400).end()
      return
    }
    const result = await fetch(target, {
      method: req.method,
      headers,
      body,
      redirect: 'manual',
    })
    const bytes = Buffer.from(await result.arrayBuffer())
    // The disposable recipient mailbox returns the last delivered message.
    // Dispatch a newly queued invitation before exposing its create response
    // so an existing account cannot pick up a prior school creation link.
    if (
      result.ok &&
      req.method === 'POST' &&
      path === '/core/onboarding/provision'
    ) {
      // Provisioning can queue an entire staff list. Allow a complete local
      // delivery cycle before reporting this batch settled to the fixture client.
      await new Promise((resolve) => setTimeout(resolve, schedulerIntervalMs))
      await draining
      await drain()
    } else if (
      result.ok &&
      req.method === 'POST' &&
      [
        '/core/commands/register-staff-member',
        '/core/commands/register-teacher',
        '/core/commands/register-guardian',
        '/core/commands/send-account-invitation',
        '/core/commands/resend-account-invitation',
        '/core/onboarding/invite-staff-members',
      ].includes(path)
    ) {
      await draining
      await drain()
    }
    let code = ''
    if (result.status >= 400)
      try {
        code = JSON.parse(bytes).code ?? ''
      } catch {}
    appendFileSync(
      file('requests.log'),
      [
        req.method,
        path.replace(/[\w-]{32,}/g, '[id]'),
        result.status,
        code,
      ].join(' ') + '\n',
    )
    for (const [h, v] of result.headers)
      if (
        ![
          'connection',
          'transfer-encoding',
          'content-encoding',
          'content-length',
          'set-cookie',
        ].includes(h)
      )
        res.setHeader(h, v)
    const cookies = result.headers.getSetCookie()
    if (cookies.length) res.setHeader('set-cookie', cookies)
    res.writeHead(result.status).end(bytes)
  } catch (e) {
    console.error('Request failed', e.name)
    res.writeHead(500).end()
  }
})
server.listen(Number(port), '127.0.0.1', () => {
  console.log('Ready', origin)
  if (manual) {
    const { staffMembers, teachers, guardians } =
      parse('tests/demo-ci.json').entities
    console.log('Local demo only. Restart to reset.')
    console.log('Staff:', staffMembers.find((p) => p.id === 'ci-st8').email)
    console.log('Teacher:', teachers.find((p) => p.id === 'ci-t1').email)
    console.log('Guardian:', guardians.find((p) => p.id === 'ci-g1').email)
    console.log('Local one-time codes:', file('otp.jsonl'))
  }
})
for (const signal of ['SIGINT', 'SIGTERM'])
  process.once(signal, async () => {
    clearInterval(interval)
    server.close()
    await browser?.close()
    await mf.dispose()
    process.exit()
  })
