// Deliberately run the production module without local-fixtures.
import assert from 'node:assert/strict'
import { generateKeyPairSync, sign } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { convertV4MiniflareOptions, Miniflare } from 'miniflare'
import { createSchoolClient } from '../../edaya_frontend/.generated/api-client/src/index'
import { createPlatformTransport } from '../../edaya_frontend/apps/webadmin/src/lib/api/platform-transport'
import fixtures from './platform.json'
import catalog from '../compatibility/permissions.json'
const testBuild = process.argv.includes('--test-build')
const folder = testBuild
  ? '.local/worker'
  : process.argv.includes('--bundle')
    ? '.local/dry-run'
    : 'build'
const entry = resolve(folder, 'index.js')
// Wrangler prefixes the Wasm module with a content hash.
const script = readFileSync(entry, 'utf8')
const wasm = script.match(/["']\.\/([\w-]+\.wasm)["']/)?.[1]
assert.ok(wasm, 'Worker entry point must import the local Wasm module')
if (process.argv.includes('--bundle')) {
  const binary = readFileSync(resolve(folder, wasm))
  for (const marker of [
    'DemoSeed',
    'demo_seeds',
    'edaya.internal/demo',
    'TEST_TRANSPORT',
  ])
    assert.ok(
      !script.includes(marker) && !binary.includes(marker),
      'Staging or local seed code in production bundle',
    )
}
const issuer = 'http://localhost:9997'
const { privateKey, publicKey } = generateKeyPairSync('ec', {
  namedCurve: 'P-256',
})
const jwks = {
  keys: [
    { ...publicKey.export({ format: 'jwk' }), kid: 'first', alg: 'ES256' },
  ],
}
function token(sub: string, strong: boolean) {
  const iat = Math.floor(Date.now() / 1000)
  const encode = (v: unknown) =>
    Buffer.from(JSON.stringify(v)).toString('base64url')
  const body =
    encode({ alg: 'ES256', kid: 'first' }) +
    '.' +
    encode({
      iss: issuer,
      aud: issuer,
      sub,
      iat,
      auth_time: iat,
      exp: iat + 300,
      email_verified: true,
      amr: strong ? ['otp', 'totp'] : ['otp'],
      ...(strong ? { mfa_time: iat } : {}),
    })
  return (
    body +
    '.' +
    sign('sha256', Buffer.from(body), {
      key: privateKey,
      dsaEncoding: 'ieee-p1363',
    }).toString('base64url')
  )
}
const mf = new Miniflare(
  convertV4MiniflareOptions({
    cf: false,
    host: '127.0.0.1',
    workers: [
      {
        name: 'edaya-first-start',
        compatibilityDate: '2026-10-23',
        modules: [
          { type: 'ESModule', path: entry },
          { type: 'CompiledWasm', path: resolve(folder, wasm) },
        ],
        durableObjects: {
          SCHOOLS: { className: 'School', useSQLite: true },
          PLATFORM: { className: 'Platform', useSQLite: true },
        },
        bindings: {
          REQUIRE_PRIVILEGED_TOTP: 'true',
          EDAYA_ISSUER: issuer,
          EDAYA_AUDIENCE: issuer,
          EDAYA_JWKS: JSON.stringify(jwks),
          EDAYA_ORIGINS: issuer,
          EDAYA_PLATFORM_BOOTSTRAP: JSON.stringify({
            subjectId: 'first-operator',
            email: 'First@Example.Test',
          }),
          // A stray test variable must have no effect on a production build.
          ...(!testBuild
            ? { EDAYA_PLATFORM_FIXTURES: JSON.stringify(fixtures) }
            : {}),
        },
      },
    ],
  }),
)
try {
  const url = (await mf.ready).origin
  const operator = (sub: string, strong = true) =>
    createSchoolClient(
      createPlatformTransport((path, init) =>
        fetch(url + path, {
          ...init,
          headers: {
            ...init?.headers,
            Authorization: 'Bearer ' + token(sub, strong),
          },
        }),
      ),
    ).platformUsers
  const op = operator('first-operator')
  await assert.rejects(operator('admin', false).me(), { status: 401 })
  await assert.rejects(operator('first-operator', false).me(), { status: 403 })
  const [me, metrics, list, initial] = await Promise.all([
    op.me(),
    op.getMetrics({}),
    op.list(),
    op.getSettings({}),
  ])
  assert.equal(me.email, 'first@example.test')
  const operatorPermissions = catalog.items
    .map(({ permission }) => permission)
    .filter(
      (permission) =>
        permission !== 'PLATFORM_REGISTER_SCHOOL' &&
        /^(PLATFORM_|S2S_CLIENT_)/.test(permission),
    )
  assert.deepEqual(me.permissions, operatorPermissions)
  assert.equal(list.length, 1)
  assert.equal(metrics.schools, 0)
  const { revision, initializedAt, ...settings } = initial
  assert.equal(revision, 1)
  assert.deepEqual(settings, {
    notifySms: true,
    notifyEmail: true,
    notifyWhatsapp: true,
    notifyPush: true,
    profilePhotoMaxBytes: 1_048_576,
    accountInvitationsEnabled: true,
    automaticInvitationsDefault: true,
    teacherCodesEnabled: true,
    teacherCodesDefault: true,
    creationInvitationsEnabled: true,
    accountInvitationTtlDays: 7,
    creationInvitationTtlDays: 7,
    ownershipTransferTtlDays: 7,
    sparkEnabled: true,
    sparkDefault: true,
  })
  const next = await op.updateSettings({
    revision,
    requestId: crypto.randomUUID(),
    settings: { ...settings, notifyPush: false },
    reason: 'Disable for empty school directory',
  })
  assert.equal(next.revision, 2)
  assert.equal(next.notifyPush, false)
  assert.equal(next.initializedAt, initializedAt)
  assert.deepEqual(await op.getSettings({}), next)
  assert.deepEqual(await op.me(), me)
  console.log(
    'PASS ' +
      folder +
      ' fresh settings, first operator, repeated access and protected directory',
  )
} finally {
  await mf.dispose()
}
