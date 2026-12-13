// Exercise the exact production upload on loopback with synthetic secrets.
import assert from 'node:assert/strict'
import { randomBytes } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { convertV4MiniflareOptions, Miniflare } from 'miniflare'

const cfg = JSON.parse(readFileSync('.release/wrangler.json', 'utf8'))
const entry = resolve('.release', cfg.main)
const script = readFileSync(entry, 'utf8')
const wasm = script.match(/["']\.\/([\w-]+\.wasm)["']/)?.[1]
assert.ok(wasm)
assert.equal(cfg.name, 'edaya-production-rs')
assert.ok(!script.includes('DemoSeed'))
const web = cfg.vars.WEBAPP_ORIGIN
const mf = new Miniflare(
  convertV4MiniflareOptions({
    cf: false,
    host: '127.0.0.1',
    workers: [{
      name: cfg.name,
      compatibilityDate: cfg.compatibility_date,
      modules: [
        { type: 'ESModule', path: entry },
        { type: 'CompiledWasm', path: resolve('.release/modules', wasm) },
      ],
      durableObjects: Object.fromEntries(cfg.durable_objects.bindings.map(
        b => [b.name, { className: b.class_name, useSQLite: true }],
      )),
      bindings: {
        ...cfg.vars,
        BETTER_AUTH_SECRET: randomBytes(48).toString('hex'),
        ACCOUNT_SECURITY_KEYS: JSON.stringify({
          [cfg.vars.ACCOUNT_SECURITY_KEY_VERSION]: randomBytes(32).toString('base64'),
        }),
        EDAYA_FILE_SECRET: randomBytes(32).toString('hex'),
        EDAYA_INVITATION_SECRET: randomBytes(32).toString('hex'),
      },
      r2Buckets: ['FILES'],
      outboundService() {
        throw Error('Unexpected external request from production smoke test')
      },
    }],
  }),
)
try {
  const url = await mf.ready
  assert.equal(url.hostname, '127.0.0.1')
  async function request(path, status, method = 'GET', origin = web) {
    const res = await fetch(new URL(path, url), {
      method, headers: { origin, 'content-type': 'application/json' },
      body: method === 'POST' ? '{}' : undefined,
    })
    assert.equal(res.status, status, path)
    if (res.ok) assert.equal(res.headers.get('access-control-allow-origin'), web)
    return res
  }
  const ref = await request('/reference', 200)
  assert.equal((await ref.json()).service, 'EDaya API')
  const methods = await request('/auth/edaya/methods', 200)
  assert.ok((await methods.json()).methods.some(m => m.key === 'email_otp'))
  const keys = await request('/.well-known/jwks.json', 200)
  assert.equal((await keys.json()).keys[0].alg, 'ES256')
  await request('/auth/edaya/session', 204, 'OPTIONS')
  await request('/auth/edaya/session', 403, 'POST', 'https://staging.app.edayaplus.com')
  await request('/core/authorization/profiles', 401)
  await request('/auth/edaya/testing/otp', 404, 'POST')
  console.log('PASS standalone production bundle, contexts, identity, access and CORS')
} finally {
  await mf.dispose()
}
