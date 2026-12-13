// Exercises only the deployable bundle. All cryptographic material is synthetic.
// The private stub is the test mail sink. No delivery provider or database connection.
import assert from 'node:assert/strict'
import {
  randomBytes,
  createCipheriv,
  createHash,
  createHmac,
  randomUUID,
} from 'node:crypto'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { checkDemo } from './staging-demo.mjs'
import {
  convertV4MiniflareOptions,
  Miniflare,
  Response as LocalResponse,
} from 'miniflare'

const cfg = JSON.parse(readFileSync('wrangler.staging.jsonc', 'utf8'))
const folder = resolve(
  process.argv.includes('--release') ? '.release/modules' : '.local/staging-bundle',
)
const entry = resolve(folder, 'index.js')
const script = readFileSync(entry, 'utf8')
const wasm = script.match(/["']\.\/([\w-]+\.wasm)["']/)?.[1]
assert.ok(wasm)
const binary = readFileSync(resolve(folder, wasm))
for (const marker of [
  'edaya_backend/',
  'EDAYA_SCHOOL_FIXTURES',
  'TEST_TRANSPORT',
  'https://fixture.internal/',
  'https://accounts.internal',
  'https://documents.internal',
  'https://notifications.internal',
]) {
  assert.ok(
    !script.includes(marker) && !binary.includes(marker),
    'Reference or fixture code in release',
  )
}
const key = randomBytes(32)
function seal(purpose, text) {
  const iv = randomBytes(12)
  const cipher = createCipheriv('aes-256-gcm', key, iv)
  cipher.setAAD(Buffer.from('edaya:' + purpose + ':v1'))
  const body = Buffer.concat([
    cipher.update(text),
    cipher.final(),
    cipher.getAuthTag(),
  ])
  return ['v1', iv.toString('base64url'), body.toString('base64url')].join('.')
}
function decodeBase32(secret) {
  const alphabet = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567'
  const bits = Array.from(secret, (c) =>
    alphabet.indexOf(c).toString(2).padStart(5, '0'),
  ).join('')
  return Buffer.from(bits.match(/.{8}/g).map((b) => parseInt(b, 2)))
}
function totp(secret = 'JBSWY3DPEHPK3PXP') {
  const counter = Buffer.alloc(8)
  counter.writeBigUInt64BE(BigInt(Math.floor(Date.now() / 30000)))
  const digest = createHmac('sha1', decodeBase32(secret))
    .update(counter)
    .digest()
  return String(
    (digest.readUInt32BE(digest[19] & 15) & 0x7fffffff) % 1000000,
  ).padStart(6, '0')
}
const email = 'admin@example.test'
const account = {
  id: 'synthetic-operator',
  name: 'Synthetic',
  status: 'active',
  securityVersion: 7,
  createdAt: 1700000000000,
  identifiers: [
    {
      id: 'email-id',
      kind: 'email',
      value: email,
      verifiedAt: 1700000000000,
      messagingPrimary: true,
      recoveryEligible: true,
    },
  ],
}
const rows = [
  {
    account,
    terms: [],
    providers: [
      { provider: 'email', subject: 'sample', kind: 'email', value: email },
    ],
    language: { locale: 'en', version: 1 },
    security: {
      secret: seal('totp', 'JBSWY3DPEHPK3PXP'),
      lastStep: 0,
      recoveryHashes: [],
    },
  },
]
const disabled = {
  account: {
    id: 'inactive',
    name: 'Inactive',
    status: 'disabled',
    securityVersion: 1,
    createdAt: 1200,
    identifiers: [],
  },
  terms: [],
  providers: [],
}
const last = seal(
  'migration/edaya-staging-rs/1',
  JSON.stringify({ target: cfg.name, rows: [disabled] }),
)
const next = createHash('sha256').update(last).digest('hex')
const encrypted = seal(
  'migration/edaya-staging-rs/1',
  JSON.stringify({ target: cfg.name, rows, next }),
)
const pin = createHash('sha256').update(encrypted).digest('hex')
const origin = cfg.vars.EDAYA_PUBLIC_ORIGIN
const browser = cfg.vars.WEBAPP_ORIGIN
const deliveries = new Map()
async function fakeProvider(request) {
  const url = new URL(request.url)
  if (url.hostname === 'edayaplus.com') {
    const locale = url.pathname === '/en/terms/' ? 'en' : 'fr'
    const html =
      '<html lang="' +
      locale +
      '"><main class="legal"><h1>Terms</h1><h2>Section</h2><p>Example agreement</p></main></html>'
    return new LocalResponse(html, { headers: { 'content-type': 'text/html' } })
  }
  if (
    url.hostname === 'graph.facebook.com' &&
    url.pathname.endsWith('/0000/messages')
  ) {
    const body = await request.json()
    const code = body.template.components[0].parameters[0].text
    assert.equal(body.template.components[1].parameters[0].text, code)
    deliveries.set(body.to, code)
    return LocalResponse.json({ messages: [{ id: 'synthetic-1' }] })
  }
  throw new Error('Unexpected outbound call')
}
const mf = new Miniflare(
  convertV4MiniflareOptions({
    cf: false,
    host: '127.0.0.1',
    workers: [
      {
        name: cfg.name,
        compatibilityDate: cfg.compatibility_date,
        modules: [
          { type: 'ESModule', path: entry },
          { type: 'CompiledWasm', path: resolve(folder, wasm) },
        ],
        durableObjects: Object.fromEntries(
          cfg.durable_objects.bindings.map((b) => [
            b.name,
            { className: b.class_name, useSQLite: true },
          ]),
        ),
        r2Buckets: ['FILES'],
        outboundService: fakeProvider,
        bindings: {
          ...cfg.vars,
          WHATSAPP_PHONE_NUMBER_ID: '0000',
          WHATSAPP_ACCESS_TOKEN: 'synthetic-only',
          BETTER_AUTH_SECRET: randomBytes(48).toString('hex'),
          ACCOUNT_SECURITY_KEYS: JSON.stringify({ v1: key.toString('base64') }),
          PLATFORM_BOOTSTRAP_EMAILS: email,
          EDAYA_FILE_SECRET: randomBytes(32).toString('hex'),
          EDAYA_INVITATION_SECRET: randomBytes(32).toString('hex'),
          EDAYA_ACCOUNT_IMPORT: pin,
        },
      },
      {
        name: 'seed-cli',
        modules: true,
        script: 'export default {}',
        compatibilityDate: cfg.compatibility_date,
        serviceBindings: { DEMO: { name: cfg.name, entrypoint: 'DemoSeed' } },
      },
    ],
  }),
)
try {
  const local = (await mf.ready).origin
  assert.equal(new URL(local).hostname, '127.0.0.1')
  const ns = await mf.getDurableObjectNamespace('IDENTITY_DB')
  const stub = ns.get(ns.idFromName('identity'))
  async function internal(action, body = {}) {
    const result = await stub.fetch('https://edaya.internal/dispatch', {
      method: 'POST',
      body: JSON.stringify({ action, body, ip: '127.0.0.1' }),
    })
    assert.equal(result.status, 200, action)
    const payload = await result.json()
    assert.ok(payload.ok, action + ' ' + (payload.error ?? 'failed'))
    return payload.ok
  }
  async function http(path, body, headers = {}, expected = 200) {
    const res = await fetch(local + path, {
      method: body === undefined ? 'GET' : 'POST',
      headers: {
        'content-type': 'application/json',
        origin: browser,
        ...headers,
      },
      body: JSON.stringify(body),
    })
    const data = await res.json()
    assert.equal(res.status, expected, path + ' ' + (data?.code ?? ''))
    if (expected === 200)
      assert.equal(res.headers.get('access-control-allow-origin'), browser)
    return { data, cookie: res.headers.get('set-cookie') }
  }
  const auth = (action, body, headers, status) =>
    http('/auth/edaya/' + action, body, headers, status)
  assert.equal((await http('/reference')).data.service, 'EDaya API')
  const r2 = await mf.getR2Bucket('FILES')
  await r2.put('rust/migration/' + pin + '.sealed', encrypted)
  await r2.put('legacy/unchanged', 'other staging worker')
  await internal('maintenance')
  await auth('session', {}, {}, 503)
  await r2.put('rust/migration/' + next + '.sealed', last)
  await internal('maintenance')
  await r2.delete('rust/migration/' + pin + '.sealed')
  await r2.delete('rust/migration/' + next + '.sealed')
  await internal('maintenance')
  assert.equal((await r2.get('legacy/unchanged')).size, 20)
  await auth('inspect', { email }, {}, 404)
  await auth('maintenance', {}, {}, 404)
  await auth('session', {}, { origin: 'https://untrusted.example' }, 403)
  assert.equal(
    (await auth('methods')).data.methods[1].defaultChannel,
    'whatsapp',
  )
  const terms = (await auth('terms')).data
  assert.equal(terms.enforced, true)
  assert.equal(terms.document.sections[0].paragraphs[0], 'Example agreement')
  const termsAcceptance = {
    locale: 'fr',
    version: terms.document.version,
    accepted: true,
  }
  const phone = {
    kind: 'phone',
    value: '+2250100000012',
    requestId: randomUUID(),
  }
  await auth('otp/start', phone, {}, 400)
  const started = (await auth('otp/start', { ...phone, termsAcceptance })).data
  assert.equal(started.delivery, 'accepted')
  const phoneCode = deliveries.get(phone.value.slice(1))
  assert.match(phoneCode, /^\d{6}$/)
  const linked = (
    await auth('otp/verify', { challenge: started.challenge, code: phoneCode })
  ).data
  assert.equal(linked.state, 'complete')
  assert.equal(linked.user.phone, phone.value)
  const otp = async (value) =>
    (
      await internal('otp/start', {
        kind: 'email',
        value,
        requestId: randomUUID(),
      })
    ).delivery
  const first = await otp(email)
  const proof = { challenge: first.challenge, code: first.code }
  assert.equal(
    (await auth('otp/status', { challenge: first.challenge })).data.lifecycle,
    'pending',
  )
  const mfa = await auth('otp/verify', proof)
  assert.equal(mfa.data.state, 'totp_required')
  await auth('otp/verify', proof, {}, 400)
  const native = { 'x-edaya-client': 'native' }
  const logged = await auth(
    'totp/verify',
    { challenge: mfa.data.challenge, code: totp() },
    native,
  )
  assert.equal(logged.data.account.id, account.id)
  assert.equal(logged.data.account.securityVersion, 7)
  assert.ok(!('security' in logged.data.account))
  assert.match(
    logged.cookie,
    /^__Host-edaya_session=.*HttpOnly; SameSite=Lax;.*Secure/,
  )
  const renewal = { ...native, authorization: 'Bearer ' + logged.data.token }
  const cookie = { cookie: logged.cookie.split(';')[0] }
  assert.equal((await auth('session', {}, cookie)).data.user.email, email)
  assert.equal((await auth('security', {}, renewal)).data.totpEnabled, true)
  assert.equal(
    (await auth('notification-language', {}, renewal)).data.locale,
    'en',
  )
  await auth('notification-language/select', { locale: 'fr' }, renewal)
  await auth(
    'access-token',
    { resource: 'https://staging.api.edayaplus.com' },
    renewal,
    400,
  )
  const access = (await auth('access-token', { resource: origin }, renewal))
    .data.accessToken
  const bearer = {
    'x-actor-kind': 'platform',
    authorization: 'Bearer ' + access,
  }
  assert.equal((await http('/.well-known/jwks.json')).data.keys[0].alg, 'ES256')
  assert.equal(
    (await http('/core/platform/me', undefined, bearer)).data.email,
    email,
  )
  assert.deepEqual(
    (await http('/core/authorization/profiles', undefined, bearer)).data
      .profiles,
    [],
  )
  const issue = {
    requestId: randomUUID(),
    email: 'owner@example.test',
    locale: 'en',
  }
  await http('/core/platform/creation-invitations/issue', issue, bearer)
  const platform = await mf.getDurableObjectNamespace('PLATFORM')
  const mail = await platform
    .get(platform.idFromName('platform'))
    .fetch('https://edaya.internal/dispatch', {
      method: 'POST',
      body: JSON.stringify({
        method: 'POST',
        path: 'internal-mail-claim',
        principal: { subject: 'administration-mail', assurance: 'verified' },
        body: null,
      }),
    })
  const invitation = (await mail.json()).message
  const verify = '/public/invitation-claims/verify'
  const complete = '/public/invitation-claims/complete'
  const token = { token: invitation.token }
  const mismatch = (await http(verify, token, cookie)).data
  assert.equal(mismatch.action, 'switch_account')
  await http(
    complete,
    { claim: mismatch.claim, requestId: randomUUID() },
    cookie,
    403,
  )
  const review = (await http(verify, token)).data
  assert.equal(review.action, 'register')
  const accepted = (
    await http(
      complete,
      { claim: review.claim, requestId: randomUUID(), termsAcceptance },
      native,
    )
  ).data
  assert.equal(accepted.state, 'accepted')
  assert.equal(accepted.kind, 'school-creation')
  assert.equal(
    (await auth('session', {}, { authorization: 'Bearer ' + accepted.token }))
      .data.user.email,
    issue.email,
  )
  await auth('sign-out-all', {}, cookie)
  await auth('session', {}, renewal, 401)
  await http('/core/platform/me', undefined, bearer, 401)
  const fresh = await otp('guardian@example.test')
  const offer = (
    await auth('otp/verify', { challenge: fresh.challenge, code: fresh.code })
  ).data
  assert.equal(offer.state, 'registration_required')
  const browserLogin = await auth('registration/complete', {
    challenge: offer.challenge,
    proof: offer.proof,
    termsAcceptance,
  })
  assert.equal(browserLogin.data.state, 'complete')
  assert.ok(!('token' in browserLogin.data))
  await http(
    '/core/platform/me',
    undefined,
    { authorization: 'Bearer ' + logged.data.token },
    401,
  )
  const freshCookie = { cookie: browserLogin.cookie.split(';')[0] }
  const setup = (await auth('totp/enroll', {}, freshCookie)).data
  const confirm = await auth(
    'totp/confirm',
    { challenge: setup.challenge, code: totp(setup.secret) },
    freshCookie,
  )
  assert.equal(confirm.data.recoveryCodes.length, 10)
  await auth('session', {}, freshCookie, 401)
  const strong = { cookie: confirm.cookie.split(';')[0] }
  const additional = (
    await auth(
      'identifiers/start',
      {
        kind: 'phone',
        value: '+2250500000012',
        requestId: randomUUID(),
        recoveryEligible: true,
      },
      strong,
    )
  ).data
  const extraProof = {
    challenge: additional.challenge,
    code: deliveries.get('2250500000012'),
  }
  const newLink = (await auth('otp/verify', extraProof, strong)).data
  assert.equal(newLink.state, 'linked')
  const identifierId = newLink.account.identifiers.find(
    (item) => item.kind === 'phone',
  ).id
  await auth('identifiers/messaging-primary', { identifierId }, strong)
  await auth('totp/disable', {}, strong)
  await auth('session', {}, strong, 401)
  console.log(
    'PASS live-mode terms and WhatsApp OTP against local provider doubles, enrollment and disable',
  )
  console.log(
    'PASS packaged standalone Rust Worker, local R2 snapshot, MFA, OTP, registration, browser and native sessions, operator, access token and revocation',
  )
  await checkDemo({ mf, r2, auth, http, otp, native, origin, termsAcceptance })
} finally {
  await mf.dispose()
}
