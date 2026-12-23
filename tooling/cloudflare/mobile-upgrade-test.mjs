// Exercise discovery through the actual Worker with a private test policy.
// No store, authentication provider or other external service is contacted.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { Miniflare, convertV4MiniflareOptions } from 'miniflare'
import { fixtureClass } from './fixture-classes.mjs'

const cfg = JSON.parse(readFileSync('apps/cloudflare/wrangler.staging.jsonc'))
const serve = process.argv[2] === '--serve'
const build = serve ? '.local/worker' : (process.argv[2] ?? '.local/worker')
const options = policy => convertV4MiniflareOptions({
  cf: false, host: '127.0.0.1',
  workers: [{
    name: cfg.name, compatibilityDate: cfg.compatibility_date,
    bindings: {
      ...cfg.vars,
      ...(policy === undefined ? {} : { EDAYA_MOBILE_UPGRADES: policy }),
    },
    modules: [
      { type: 'ESModule', path: resolve(build, 'index.js') },
      { type: 'CompiledWasm', path: resolve(build, 'index_bg.wasm') },
    ],
    durableObjects: Object.fromEntries(cfg.durable_objects.bindings.map(b =>
      [b.name, { className: fixtureClass(b.class_name), useSQLite: true }])),
    outboundService: () => { throw Error('Unexpected external request') },
  }],
})
const mf = new Miniflare(options())
const report = {
  'X-Edaya-Client': 'native',
  'X-Edaya-App': 'guardian',
  'X-Edaya-Platform': 'android',
  'X-Edaya-Build': '41',
}
const active = { enabled: true, minimum: 42, verifiedAvailableBuild: 43 }
const policy = rule => JSON.stringify({ guardian: { android: rule } })
async function discover(headers, minimum = null) {
  const response = await mf.dispatchFetch('http://127.0.0.1/auth/edaya/methods', { headers })
  assert.equal(response.status, 200)
  assert.equal(response.headers.get('cache-control'), 'no-store')
  assert.equal(response.headers.get('x-edaya-upgrade-minimum'), minimum)
  return response.json()
}
try {
  const methods = await discover({})
  assert.deepEqual(await discover(report), methods)
  await mf.setOptions(options(policy(active)))
  assert.deepEqual(await discover(report, '42'), methods)
  if (serve) {
    console.log('EDAYA_UPGRADE_TEST_ORIGIN=' + (await mf.ready).origin)
    await new Promise(done => {
      process.once('SIGINT', done)
      process.once('SIGTERM', done)
    })
  } else {
    const check = async (changes, expected = null) => {
      const headers = { ...report, ...changes }
      assert.deepEqual(await discover(headers, expected), methods)
    }
    for (const build of ['1', '40', '41']) await check({ 'X-Edaya-Build': build }, '42')
    for (const build of ['42', '43', '2147483647', '2147483648', '0', '-1', '041', '+41', '4.1', 'abc']) {
      await check({ 'X-Edaya-Build': build })
    }
    for (const key of Object.keys(report)) {
      const partial = { ...report }
      delete partial[key]
      assert.deepEqual(await discover(partial), methods)
    }
    assert.deepEqual(await discover({}), methods)
    await check({ 'X-Edaya-Client': 'web' })
    await check({ 'X-Edaya-App': 'other' })
    await check({ 'X-Edaya-Platform': 'web' })
    for (const app of ['guardian', 'teacher']) {
      for (const platform of ['ios', 'android']) {
        const headers = { 'X-Edaya-App': app, 'X-Edaya-Platform': platform }
        await check(headers, app === 'guardian' && platform === 'android' ? '42' : null)
      }
    }
    const teacher = { 'X-Edaya-App': 'teacher', 'X-Edaya-Platform': 'ios' }
    const both = enabled => JSON.stringify({
      guardian: { android: { ...active, enabled } },
      teacher: { ios: { ...active, minimum: 43 } },
    })
    for (const enabled of [true, false]) {
      await mf.setOptions(options(both(enabled)))
      await check({}, enabled ? '42' : null)
      await check(teacher, '43')
    }
    for (const malformed of [
      '{', 'null', policy({ ...active, enabled: false }),
      policy({ enabled: true, minimum: 42 }),
      policy({ ...active, minimum: '42' }),
      policy({ ...active, verifiedAvailableBuild: 41 }),
      policy({ ...active, minimum: 0 }),
    ]) {
      await mf.setOptions(options(malformed))
      await check({})
    }
    console.log('Mobile discovery, reporting, availability and independent suspension passed')
  }
} finally {
  await mf.dispose()
}
