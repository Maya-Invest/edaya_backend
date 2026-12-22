// Disposable local-only Worker for the real web and mobile client suites.
// No live credentials, backend service bindings or network provider calls.
import { fixtureClass } from './fixture-classes.mjs'
import { createInterface } from 'node:readline'
import { appendFileSync, readFileSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { resolve } from 'node:path'
import { queueOptions } from './queues.mjs'

import {
  convertV4MiniflareOptions,
  Miniflare,
  Response as LocalResponse,
} from 'miniflare'

process.umask(0o077)

const lines = createInterface({ input: process.stdin })[Symbol.asyncIterator]()
async function receive() {
  const { value, done } = await lines.next()
  if (done) throw Error('Launcher stopped')
  return JSON.parse(value)
}
const { label, port, dir, manual, bindings, build, allowed, config } = await receive()
const file = (name) => resolve(dir, name)
const read = (path) => readFileSync(path, 'utf8')
const parse = (path) => JSON.parse(read(path))
const origin = bindings.EDAYA_PUBLIC_ORIGIN
const web = bindings.WEBAPP_ORIGIN
const hosts = new Set([new URL(origin).host])
if (manual) {
  hosts.add('127.0.0.1:' + port)
  hosts.add('10.0.2.2:' + port)
}
const cfg = parse(config ?? 'apps/cloudflare/wrangler.staging.jsonc')
const storageCase = /^do-storage-(\d+)-(\d+)$/.exec(label)
const profile = label === 'do-profile' || storageCase
  ? (await import('./do-cost/profile.mjs')).profiler(build, cfg)
  : null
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
    const { chromium } = await import('playwright')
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
    const inviteUrl = web + data.invitePath
    invitations.set(destination, { token, kind, inviteUrl })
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
const options = () =>
  convertV4MiniflareOptions({
    cf: false,
    host: '127.0.0.1',
    workers: [
      {
        name: cfg.name,
        compatibilityDate: cfg.compatibility_date,
        modules: [
          ...(profile ? [profile.module] : []),
          { type: 'ESModule', path: resolve(build, 'index.js') },
          { type: 'CompiledWasm', path: resolve(build, 'index_bg.wasm') },
        ],
        durableObjects: Object.fromEntries(
          cfg.durable_objects.bindings.map((b) => [
            b.name,
            {
              className: fixtureClass(b.class_name),
              useSQLite: true,
              ...(bindings.EDAYA_FIXTURES && fixtureClass(b.class_name) === 'Platform'
                ? { unsafeUniqueKey: 'demo-platform' }
                : {}),
            },
          ]),
        ),
        // Profile HTTP work separately from asynchronous queue consumption.
        ...(profile ? { queueProducers: queueOptions(cfg).queueProducers } : queueOptions(cfg)),
        r2Buckets: ['FILES'],
        bindings,
        serviceBindings: { TEST_TRANSPORT: transport, ...profile?.services },
        outboundService: () => {
          throw Error('Blocked external request')
        },
      },
    ],
  })
const mf = new Miniflare(options())
let local = (await mf.ready).origin

console.log(JSON.stringify({ local }))
const { schools, platform, objects } = await receive()
if (schools) {
  if (storageCase) {
    const { scaleRoster } = await import('./do-cost/roster.mjs')
    scaleRoster(schools[0], Number(storageCase[1]), Number(storageCase[2]))
    profile.finishRegistration()
    const ns = await mf.getDurableObjectNamespace('DELIVERY_LIMITERS')
    const target = { deliveryLimiter: ['email', 'primary'] }
    const limiter = ns.get(ns.idFromName('v1/' + JSON.stringify(target)))
    const reservation = await limiter.fetch('https://edaya.internal/partition', {
      method: 'POST', body: JSON.stringify({ version: 1, target, request: { quota: 'storage-probe' } }),
    })
    if (reservation.status !== 200 || !Number.isFinite(await reservation.json()))
      throw Error('Expected a local limiter reservation')
  }
  bindings.EDAYA_FIXTURES = JSON.stringify(schools)
  bindings.EDAYA_PLATFORM_FIXTURES = JSON.stringify(platform)
  const seeded = options()
  await mf.setOptions(seeded)
  local = (await mf.ready).origin
  const bucket = await mf.getR2Bucket('FILES', cfg.name)
  for (const { key, bytes, contentType } of objects)
    await bucket.put(key, Buffer.from(bytes, 'base64'), {
      httpMetadata: { contentType },
    })
  deliveries.clear()
  writeFileSync(file('otp.jsonl'), '')
}
if (new URL(local).hostname !== '127.0.0.1') throw Error('Loopback required')
const worker = await mf.getWorker(cfg.name)
const schedulerIntervalMs = 300_000
let draining
function drain() {
  draining ??= worker.scheduled({ cron: '* * * * *' }).finally(() => {
    draining = null
  })
  return draining
}
// Queue delivery must work without synthetic cron ticks.
const interval = setInterval(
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
        const { email } = JSON.parse(body)
        for (let i = 0; i < 100 && !invitations.has(email); i++)
          await new Promise((resolve) => setTimeout(resolve, 20))
        return send(invitations.get(email) ?? null)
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
// Keep idle connections alive between Flutter widget interactions.
server.keepAliveTimeout = 120_000
server.listen(Number(port), '127.0.0.1', () => {
  console.log(JSON.stringify({ ready: origin }))
})
async function close() {
  clearInterval(interval)
  server.close()
  await browser?.close()
  await mf.dispose()
  process.exit()
}
for (const signal of ['SIGINT', 'SIGTERM']) process.once(signal, close)
if (profile) {
  for await (const line of lines) {
    if (!JSON.parse(line).take) throw Error('Expected counter request')
    console.log(JSON.stringify(profile.take()))
  }
  await close()
} else lines.next().then(close)
