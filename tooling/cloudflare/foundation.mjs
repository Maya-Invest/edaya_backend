// Run the exact libtest inventory against the Rust cases compiled for Wasm.
// No test decisions, assertions, database, or business code run in Node.
import { deepStrictEqual } from 'node:assert'
import { readFileSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { Miniflare, convertV4MiniflareOptions } from 'miniflare'

const build = resolve('.local/foundation')
const cfg = JSON.parse(readFileSync('apps/cloudflare/wrangler.staging.jsonc'))
const names = JSON.parse(readFileSync(process.argv[2]))
const short = name => name.split('::').at(-1)
const options = convertV4MiniflareOptions({
  cf: false, host: '127.0.0.1',
  workers: [{
    name: 'foundation', compatibilityDate: cfg.compatibility_date,
    modules: [
      { type: 'ESModule', path: resolve(build, 'foundation-worker.mjs'),
        contents: readFileSync('tooling/cloudflare/foundation-worker.mjs', 'utf8') },
      { type: 'ESModule', path: resolve(build, 'index.js') },
      { type: 'CompiledWasm', path: resolve(build, 'index_bg.wasm') },
    ],
    durableObjects: { SCENARIOS: { className: 'Scenario', useSQLite: true } },
    outboundService: () => { throw Error('External requests disabled') },
  }],
})

const results = {}
let mf
async function run(name) {
  mf ??= new Miniflare(options)
  const namespace = await mf.getDurableObjectNamespace('SCENARIOS')
  const stub = namespace.get(namespace.idFromName(name))
  const response = await stub.fetch('https://edaya.internal/' + short(name))
  if (!response.ok) throw Error(await response.text())
  return response.json()
}
try {
  deepStrictEqual(await run('inventory'), names.map(short).sort(), 'Wasm and libtest inventories differ')
  for (const name of names) {
    try {
      results[name] = await run(name)
    } catch (error) {
      console.error('FAILED', name, error)
      process.exitCode = 1
      // An assertion panic traps the Wasm instance. Do not reuse it.
      await mf.dispose()
      mf = undefined
    }
  }
  writeFileSync(process.argv[3], JSON.stringify(results, null, 2))
  console.log(Object.keys(results).length, 'of', names.length, 'foundation cases passed on Miniflare')
} finally {
  await mf?.dispose()
}
