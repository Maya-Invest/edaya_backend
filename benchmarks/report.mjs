import { readFileSync, writeFileSync, mkdirSync } from 'node:fs'
import { gzipSync, gunzipSync } from 'node:zlib'
import { createHash } from 'node:crypto'
import { execFileSync } from 'node:child_process'
import { summarize } from './statistics.mjs'
import { cases } from './workloads.mjs'
import { run } from './session.mjs'

const staging = process.argv.includes('--staging')
const target = staging ? run + '/staging-report' : 'performance'
mkdirSync(target, { recursive: true })
const path = target + '/evidence.json.gz'
const readSource = (name) =>
  JSON.parse(readFileSync(run + '/' + name + '.json'))
if (process.argv.includes('--capture')) {
  const api = readSource(staging ? 'staging' : 'api')
  if (!api.meta.finished) throw Error('Measurement incomplete')
  const data = { api }
  if (!staging) {
    data.web = readSource('browser')
    data.mobile = readSource('mobile')
    data.scale = readSource('scale')
    const git = (dir, ...args) =>
      execFileSync('git', ['-C', dir, ...args], { encoding: 'utf8' }).trim()
    api.meta.clients = {}
    for (const [name, dir] of Object.entries({
      v1: process.env.EDAYA_REFERENCE_ROOT ?? '../edaya_backend',
      web: process.env.EDAYA_FRONTEND_ROOT ?? '../edaya_frontend',
      mobile: process.env.EDAYA_MOBILE_ROOT ?? '../edaya_mobile',
    })) {
      api.meta.clients[name] = {
        revision: git(dir, 'rev-parse', '--short', 'HEAD'),
        dirty: !!git(dir, 'status', '--short'),
      }
    }
    api.meta.wasm = createHash('sha256')
      .update(readFileSync('.local/worker/index_bg.wasm'))
      .digest('hex')
    api.meta.bun = execFileSync('bun', ['--version'], {
      encoding: 'utf8',
    }).trim()
    api.meta.dart = execFileSync(
      process.env.DART_BIN ?? 'dart',
      ['--version'],
      { encoding: 'utf8' },
    ).trim()
  }
  data.routes = cases
    .filter((c) => api.blocks.some((b) => b.rows.some((r) => r[0] === c.name)))
    .map(({ name, role, path, body }) => ({
      name,
      role,
      path,
      method: body ? 'POST' : 'GET',
    }))
  writeFileSync(path, gzipSync(JSON.stringify(data), { level: 9 }), {
    mode: 0o644,
  })
}
const source = JSON.parse(gunzipSync(readFileSync(path)))
const summary = summarize(source)
const json = JSON.stringify(summary, null, 2)
writeFileSync(target + '/summary.json', json + '\n', { mode: 0o644 })
const html = readFileSync('benchmarks/report.html', 'utf8').replace(
  '/* DATA */',
  () => JSON.stringify(summary).replaceAll('<', '\\u003c'),
)
writeFileSync(target + '/index.html', html, { mode: 0o644 })
console.log(target + '/index.html')
