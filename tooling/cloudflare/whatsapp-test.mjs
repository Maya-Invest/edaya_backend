// Only local provider responses and synthetic callback credentials.
import assert from 'node:assert/strict'
import {
  createHmac,
  generateKeyPairSync,
  randomBytes,
  randomUUID,
} from 'node:crypto'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { Miniflare, Response, convertV4MiniflareOptions } from 'miniflare'
import { setTimeout as delay } from 'node:timers/promises'
import { queueOptions } from './queues.mjs'
import { fixtureClass } from './fixture-classes.mjs'

const cfg = JSON.parse(readFileSync('apps/cloudflare/wrangler.staging.jsonc'))
const build = process.argv[2] ?? '.local/worker'
const token = randomBytes(32).toString('hex')
const secret = randomBytes(32).toString('hex')
const sent = []
const logs = []
// Miniflare forwards workerd alarm cancellation warnings alongside application logs.
// Only recognize the complete runtime diagnostic, including the generated actor ID.
const alarmCancellation =
  /^NOSENTRY SQLite alarm handler canceled with requestScheduledAlarm\.; scheduledTime = \d{10}(?:\.\d{1,3})?s; localAlarmState\.orDefault\(kj::UNIX_EPOCH\) = \d{10}(?:\.\d{1,3})?s; actorId = [a-f0-9]{64}$/
const bindings = {
  BETTER_AUTH_SECRET: randomBytes(32).toString('hex'),
  EDAYA_SIGNING_KEY: generateKeyPairSync('ec', { namedCurve: 'P-256' })
    .privateKey.export({ format: 'der', type: 'pkcs8' })
    .toString('base64url'),
  ACCOUNT_SECURITY_KEYS: JSON.stringify({
    v1: randomBytes(32).toString('base64'),
  }),
  ...cfg.vars,
  AUTH_TERMS_MODE: 'off',
  PAUSE_API: 'false',
  WHATSAPP_WEBHOOK_VERIFY_TOKEN: token,
  WHATSAPP_ACCESS_TOKEN: 'fixture',
  WHATSAPP_APP_SECRET: secret,
  WHATSAPP_PHONE_NUMBER_ID: '101',
  WHATSAPP_BUSINESS_ACCOUNT_ID: '102',
}
// Interrupt one ledger operation, leaving pacing and all other calls intact.
const ledgerFault = `
  import * as worker from './index.js'
  export * from './index.js'
  export { default } from './index.js'
  export class DeliveryLimiter {
    constructor(state, env) {
      this.owner = new worker.DeliveryLimiter(state, env)
      this.stage = env.FAIL_LEDGER
    }
    alarm() { return this.owner.alarm() }
    async fetch(req) {
      const { request } = await req.clone().json()
      if (request.whatsapp?.[this.stage]) return new Response(null, { status: 503 })
      return this.owner.fetch(req)
    }
  }
`
const options = (overrides) =>
  convertV4MiniflareOptions({
    cf: false,
    handleStructuredLogs: ({ level, message }) => {
      if (level === 'warn' && alarmCancellation.test(message)) return
      logs.push(message)
    },
    host: '127.0.0.1',
    workers: [
      {
        name: cfg.name,
        ...queueOptions(cfg),
        compatibilityDate: cfg.compatibility_date,
        bindings: { ...bindings, ...overrides },
        modules: [
          ...(overrides?.FAIL_LEDGER
            ? [{ type: 'ESModule', path: resolve(build, 'ledger.mjs'), contents: ledgerFault }]
            : []),
          { type: 'ESModule', path: resolve(build, 'index.js') },
          { type: 'CompiledWasm', path: resolve(build, 'index_bg.wasm') },
        ],
        durableObjects: Object.fromEntries(
          cfg.durable_objects.bindings.map((b) => [
            b.name,
            { className: fixtureClass(b.class_name), useSQLite: true },
          ]),
        ),
        outboundService: async (request) => {
          assert.equal(
            request.url,
            'https://graph.facebook.com/' +
              cfg.vars.WHATSAPP_API_VERSION +
              '/101/messages',
          )
          const message = await request.json()
          sent.push({
            reference: message.biz_opaque_callback_data,
            to: message.to,
          })
          // Invalid JSON after a 200 leaves acceptance unknown.
          if (message.to === '2250700000131')
            return new Response('private provider error ' + JSON.stringify(message))
          if (['2250700000127', '2250700000130'].includes(message.to))
            return Response.json(
              { error: { code: 100, message: 'private provider error', details: message } },
              { status: 400 },
            )
          return Response.json({
            messages: [
              { id: sent.length <= 2 ? 'wamid.1' : 'wamid.' + sent.length },
            ],
          })
        },
      },
    ],
  })
const mf = new Miniflare(options())
const url = 'http://127.0.0.1/auth/edaya/whatsapp/webhook'
const query =
  '?hub.mode=subscribe&hub.verify_token=' + token + '&hub.challenge=00821'
async function check(status, path = query, init) {
  const result = await mf.dispatchFetch(url + path, init)
  assert.equal(result.status, status)
  assert.equal(result.headers.get('cache-control'), 'no-store')
  return result
}
const envelope = (changes, id = '102') =>
  JSON.stringify(
    {
      object: 'whatsapp_business_account',
      entry: [{ id, time: 1800000000, changes }],
    },
    null,
    2,
  )
const messages = (statuses, number = '101') => ({
  field: 'messages',
  value: { metadata: { phone_number_id: number }, statuses },
})
const unknown = {
  id: 'wamid.unknown',
  recipient_id: '2250700000123',
  timestamp: '1800000000',
  status: 'sent',
}
const body = envelope([messages([unknown])])
const sign = (body) =>
  'sha256=' + createHmac('sha256', secret).update(body).digest('hex')
async function post(status, raw = body, signature = sign(raw)) {
  const res = await check(status, '', {
    method: 'POST',
    body: raw,
    headers: {
      'Content-Type': 'application/json',
      'X-Hub-Signature-256': signature,
    },
  })
  const data = await res.json()
  if (status === 200) assert.deepEqual(data, { success: true })
  return data
}
async function provider(request) {
  const ns = await mf.getDurableObjectNamespace('DELIVERY_LIMITERS')
  const target = { deliveryLimiter: ['whatsapp', 'primary'] }
  const result = await ns
    .get(ns.idFromName('v1/' + JSON.stringify(target)))
    .fetch('https://edaya.internal/partition', {
      method: 'POST',
      body: JSON.stringify({
        version: 1,
        target,
        request: { whatsapp: request },
      }),
    })
  assert.equal(result.status, 200)
  return result.json()
}
async function sendQueuedMessages() {
  const rpc = async (binding, target, input) => {
    const ns = await mf.getDurableObjectNamespace(binding)
    const annual = input.path === '/core/commands/submit-attendance'
    const result = await ns
      .get(ns.idFromName('v1/' + JSON.stringify(target)))
      .fetch('https://edaya.internal/' + (annual ? 'partition' : 'dispatch'), {
        method: 'POST',
        body: JSON.stringify(
          annual ? { version: 1, target, request: { execute: input } } : input,
        ),
      })
    const data = await result.json()
    assert.equal(result.status, 200, data.code)
    return data
  }
  const identity = async (action, body) => {
    const response = await rpc(
      'ACCOUNTS',
      { account: 'fixture-runner' },
      { action, body, ip: '127.0.0.1' },
    )
    assert.ok(response.ok, response.error)
    return response.ok
  }
  const phone = '+2250700000126'
  const {
    delivery: { challenge, code },
  } = await identity('otp/start', {
    kind: 'phone',
    value: phone,
    requestId: randomUUID(),
  })
  const {
    body: {
      user: { id: subjectId },
    },
  } = await identity('otp/verify', { challenge, code })

  const load = (file) =>
    JSON.parse(readFileSync('testing/backend/fixtures/' + file + '.json'))
  const [school] = load('schools')
  school.school.ownerSubjectId = 'owner'
  school.guardians[0].subjectId = subjectId
  school.profiles.find((p) => p.kind === 'guardian').subjectId = subjectId
  const platform = load('platform')
  platform.schools[0].policy.notifications = null
  platform.settings.notifyWhatsapp = true
  await mf.setOptions(
    options({
      PAUSE_JOBS: 'false',
      PAUSE_SCHEDULER: 'false',
      EDAYA_INVITATION_SECRET: randomBytes(32).toString('hex'),
      EDAYA_PLATFORM_FIXTURES: JSON.stringify(platform),
      EDAYA_FIXTURES: JSON.stringify([school]),
      EMAIL: {},
    }),
  )
  const policy = await rpc('PLATFORM', 'platform', {
    principal: { subject: 'admin', assurance: 'verified' },
    method: 'POST',
    path: 'internal-school-policy',
    body: 'eden',
  })
  const command = (name, body) =>
    rpc(
      name === 'submit-attendance' ? 'SCHOOL_YEARS' : 'SCHOOLS',
      name === 'submit-attendance'
        ? { schoolYear: ['eden', 'y1'] }
        : { school: 'eden' },
      {
        principal: { subject: 'owner', assurance: 'verified' },
        school: 'eden',
        actor: 'staff-id',
        kind: 'staff',
        policy,
        method: 'POST',
        path: '/core/commands/' + name,
        body,
      },
    )
  const method = { allowed: ['whatsapp'], default: 'whatsapp' }
  await command('update-school-notification-configuration', {
    schoolId: 'eden',
    events: { 'attendance.recorded': { phone: true } },
    phonePolicy: { business: method, invitation: method },
  })
  await command('register-teacher', {
    id: 'teacher-invited',
    requestId: randomUUID(),
    firstName: 'Sam',
    lastName: 'Jones',
    schoolId: 'eden',
    phone: '+2250700000125',
  })
  await command('send-account-invitation', {
    kind: 'teacher',
    targetId: 'teacher-invited',
    contactChannel: 'phone',
    contactValue: '+2250700000125',
    phoneMethod: 'whatsapp',
  })
  const waitForSend = async (index) => {
    for (let i = 0; i < 160; i++) {
      if (
        sent[index] &&
        (await provider({ inspect: sent[index].reference })).status ===
          'accepted'
      )
        return sent[index]
      await delay(50)
    }
    assert.fail('Expected one queued WhatsApp message for ' + index)
  }
  const invite = await waitForSend(2)
  const ns = await mf.getDurableObjectNamespace('ACCOUNTS')
  const target = { account: subjectId }
  const prefs = await ns
    .get(ns.idFromName('v1/' + JSON.stringify(target)))
    .fetch('https://edaya.internal/partition', {
      method: 'POST',
      body: JSON.stringify({
        version: 1,
        target,
        request: {
          messaging: {
            account: {
              subjectId,
              kind: 'guardian',
              schoolId: 'eden',
              profileId: 'guardian-id',
            },
            primary: { phone, methods: ['whatsapp'] },
            initial: {
              emailSource: 'use_sign_in',
              phoneSource: 'use_sign_in',
              emailEnabled: true,
              phoneEnabled: false,
              pushEnabled: false,
              phoneMethod: 'school_default',
            },
            action: {
              Update: {
                emailEnabled: false,
                phoneEnabled: true,
                phoneMethod: 'whatsapp',
              },
            },
          },
        },
      }),
    })
  assert.equal(prefs.status, 200)
  await command('enroll-student', {
    studentId: 's1',
    classGroupId: 'a',
    id: 'e1',
    enrolledAt: '2026-09-01T00:00:00Z',
  })
  await command(
    'submit-attendance',
    JSON.parse(readFileSync('testing/application/fixtures/attendance.json')),
  )
  return [invite, await waitForSend(3)]
}
try {
  // Meta matches the exact approved spelling for each language.
  const announcementEn = 'annoucement_published'
  const announcementFr = 'announcement_publised'
  const feedbackFr = 'family_feedback_published_1'
  const review = (name, language, event, time) =>
    post(
      200,
      JSON.stringify({
        object: 'whatsapp_business_account',
        entry: [
          {
            id: '102',
            time,
            changes: [
              {
                field: 'message_template_status_update',
                value: {
                  message_template_name: name,
                  message_template_language: language,
                  event,
                },
              },
            ],
          },
        ],
      }),
    )
  await review(announcementEn, 'en', 'APPROVED', 1000)
  await review(announcementFr, 'fr', 'REJECTED', 1100)
  await review(announcementEn, 'en', 'PAUSED', 1200)
  await review(announcementEn, 'en', 'APPROVED', 1000)
  await review(feedbackFr, 'fr', 'APPROVED', 1300)
  await review('family_feedback_published', 'en', 'PENDING', 1300)
  await review('announcement_published', 'fr', 'APPROVED', 1400)
  await review(feedbackFr, 'en', 'REJECTED', 1400)
  const reviews = await provider({ reviews: '102' })
  assert.deepEqual(
    reviews.map((r) => [r.name, r.language, r.status]).sort(),
    [
      [announcementEn, 'en', 'paused'],
      [announcementFr, 'fr', 'rejected'],
      [feedbackFr, 'fr', 'approved'],
      ['family_feedback_published', 'en', 'pending'],
    ].sort(),
  )
  const login = await mf.dispatchFetch(
    'http://127.0.0.1/auth/edaya/otp/start',
    {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({
        kind: 'phone',
        channel: 'whatsapp',
        value: '+2250700000123',
        requestId: randomUUID(),
      }),
    },
  )
  const outcome = await login.json()
  assert.equal(login.status, 200, outcome.code)
  assert.equal(sent.length, 1)
  const [{ reference, to }] = sent
  assert.equal(to, '2250700000123')
  const inspect = () => provider({ inspect: reference })
  assert.equal((await inspect()).status, 'accepted')
  assert.ok(reference !== outcome.challenge)
  const update = {
    ...unknown,
    id: 'wamid.1',
    biz_opaque_callback_data: reference,
    status: 'delivered',
    timestamp: String(Math.floor(Date.now() / 1000)),
  }
  const notify = (changes) =>
    post(200, envelope([messages([{ ...update, ...changes }])]))
  await post(403, envelope([messages([update]), messages([update], '999')]))
  await post(
    400,
    envelope([messages([update, { ...update, recipient_id: null }])]),
  )
  await notify({ id: 'unmatched' })
  await notify({ recipient_id: '15555550999' })
  await notify({ biz_opaque_callback_data: 'another' })
  assert.equal((await inspect()).status, 'accepted')
  await notify({ status: 'sent', biz_opaque_callback_data: undefined })
  assert.equal((await inspect()).status, 'sent')
  await notify({ status: 'failed' })
  assert.equal((await inspect()).status, 'failed')
  await notify({})
  await mf.setOptions(options())
  await notify({})
  await notify({ status: 'sent' })
  assert.equal((await inspect()).status, 'delivered')
  await notify({ status: 'read' })
  assert.equal((await inspect()).status, 'read')
  const auth = async (action, body) => {
    const response = await mf.dispatchFetch(
      'http://127.0.0.1/auth/edaya/' + action,
      {
        method: 'POST',
        headers: { 'content-type': 'application/json' },
        body: JSON.stringify(body),
      },
    )
    assert.equal(response.status, 200)
    return response.json()
  }
  assert.equal(
    (await auth('otp/status', { challenge: outcome.challenge })).lifecycle,
    'pending',
  )
  // A duplicate provider ID forces the post-acceptance ledger commit to fail.
  // A repeated client request must never send a second copy.
  const next = {
    kind: 'phone',
    channel: 'whatsapp',
    value: '+2250700000124',
    requestId: randomUUID(),
  }
  for (let i = 0; i < 2; i++)
    assert.equal((await auth('otp/start', next)).delivery, 'uncertain')
  assert.equal(sent.length, 2)
  await post(
    503,
    envelope([
      messages([
        {
          ...update,
          recipient_id: sent[1].to,
          biz_opaque_callback_data: sent[1].reference,
        },
      ]),
    ]),
  )
  assert.equal((await inspect()).status, 'read')
  const inspectUncertain = () => provider({ inspect: sent[1].reference })
  assert.equal((await inspectUncertain()).provisional, undefined)
  const unbound = {
    ...update,
    id: 'wamid.unbound',
    recipient_id: sent[1].to,
    biz_opaque_callback_data: sent[1].reference,
  }
  await post(
    503,
    envelope([messages([{ ...unbound, biz_opaque_callback_data: undefined }])]),
  )
  assert.equal((await inspectUncertain()).provisional, undefined)
  await post(503, envelope([messages([unbound])]))
  await mf.setOptions(options())
  const unresolved = await inspectUncertain()
  assert.equal(unresolved.status, 'sending')
  assert.equal(unresolved.id, null)
  assert.equal(unresolved.provisional?.id, 'wamid.unbound')
  assert.equal(unresolved.provisional.status, 'delivered')
  assert.equal(unresolved.recipient, undefined)
  assert.equal((await auth('otp/start', next)).delivery, 'uncertain')
  assert.equal(sent.length, 2)
  await post(403, body, '')
  await post(403, body, 'sha256=xx')
  await post(403, body + ' ', sign(body))
  await post(400, '{')
  await post(400, '{}')
  await post(400, body.replace('whatsapp_business_account', 'other'))
  await post(403, envelope([messages([unknown])], '999'))
  await post(403, envelope([messages([unknown], '999')]))
  await post(400, envelope([messages([{ ...unknown, timestamp: 'bad' }])]))
  await post(200)
  const [invite, notice] = await sendQueuedMessages()
  assert.equal(invite.to, '2250700000125')
  await notify({
    id: 'wamid.3',
    recipient_id: invite.to,
    biz_opaque_callback_data: invite.reference,
    timestamp: String(Math.floor(Date.now() / 1000)),
  })
  const result = await provider({ inspect: invite.reference })
  assert.ok(result.source.invitation)
  assert.equal(result.status, 'delivered')
  assert.equal(sent.length, 4)
  assert.equal(notice.to, '2250700000126')
  const schoolReceipt = {
    id: 'wamid.4',
    recipient_id: notice.to,
    biz_opaque_callback_data: notice.reference,
    timestamp: String(Math.floor(Date.now() / 1000)),
  }
  await notify(schoolReceipt)
  await notify(schoolReceipt)
  const history = await provider({ inspect: notice.reference })
  assert.equal(history.source.school.school, 'eden')
  assert.equal(history.status, 'delivered')
  const refusal = { ...next, value: '+2250700000127', requestId: randomUUID() }
  for (let i = 0; i < 2; i++)
    assert.equal((await auth('otp/start', refusal)).delivery, 'uncertain')
  assert.equal(sent.length, 5)
  const rejected = await provider({ inspect: sent[4].reference })
  assert.equal(rejected.status, 'rejected')
  await notify({
    id: 'wamid.rejected',
    recipient_id: sent[4].to,
    biz_opaque_callback_data: undefined,
  })
  const checkPhone = async (expected) => {
    const response = await mf.dispatchFetch(
      'http://127.0.0.1/auth/edaya/methods',
    )
    assert.equal(response.status, 200)
    const phone = (await response.json()).methods.find(
      (m) => m.kind === 'phone',
    )
    assert.equal(phone.available, expected)
    assert.deepEqual(phone.channels, expected ? ['whatsapp'] : [])
  }
  await checkPhone(true)
  await mf.setOptions(options({ WHATSAPP_AUTH_TEMPLATES: '{}' }))
  const misconfigured = { ...next, value: '+2250700000128', requestId: randomUUID() }
  assert.equal((await auth('otp/start', misconfigured)).delivery, 'uncertain')
  assert.equal(sent.length, 5)
  for (const [stage, value, sends] of [
    ['prepare', '+2250700000129', 5],
    ['reject', '+2250700000130', 6],
    ['', '+2250700000131', 7],
  ]) {
    await mf.setOptions(options({ FAIL_LEDGER: stage }))
    const request = { ...next, value, requestId: randomUUID() }
    for (let i = 0; i < 2; i++)
      assert.equal((await auth('otp/start', request)).delivery, 'uncertain')
    assert.equal(sent.length, sends)
  }
  await mf.setOptions(options({ WHATSAPP_ACCESS_TOKEN: '' }))
  await checkPhone(false)
  for (const key of [
    'WHATSAPP_WEBHOOK_VERIFY_TOKEN',
    'WHATSAPP_APP_SECRET',
    'WHATSAPP_PHONE_NUMBER_ID',
    'WHATSAPP_BUSINESS_ACCOUNT_ID',
  ]) {
    await mf.setOptions(options({ [key]: '' }))
    await checkPhone(false)
    await post(503)
    await check(503)
  }
  await mf.setOptions(options())
  const challenge = await check(200)
  assert.match(challenge.headers.get('content-type'), /^text\/plain/)
  assert.equal(await challenge.text(), '00821')
  await check(403, query.replace(token, 'wrong'))
  await check(403, query.replace('subscribe', 'unsubscribe'))
  await check(403, query.replace('00821', ''))
  await check(403, query + '&hub.verify_token=wrong')
  await mf.setOptions(options({ PAUSE_API: 'true' }))
  await post(503)
  await check(503)
} finally {
  await mf.dispose()
}
// The simulated collision also produces SQLite errors and the queue emits timing metrics.
const expected = [
  'otp.failure operation=start stage=whatsapp_accept',
  'otp.failure operation=start stage=provider_rejected',
  'otp.failure operation=start stage=configuration',
  'otp.failure operation=start stage=whatsapp_prepare',
  'otp.failure operation=start stage=whatsapp_reject',
  'otp.failure operation=start stage=provider_uncertain',
]
assert.ok(
  logs.every(line =>
    expected.includes(line) ||
    line === 'SQLite statement failed' ||
    /^dispatch\.published count=\d+ owner=(school|platform)$/.test(line) ||
    /^dispatch\.completed queue=edaya-staging-rs-notifications outcome=sent wait_ms=\d+ work_ms=\d+ attempt=\d+$/.test(line)),
  'Unexpected WhatsApp diagnostic',
)
assert.deepEqual(logs.filter(line => line.startsWith('otp.failure')), expected)
console.log(
  'WhatsApp callback, scope, signed receipts, replay, storage failure, template variants and pause passed',
)
