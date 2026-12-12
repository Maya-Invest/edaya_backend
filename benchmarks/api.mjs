// Paired blocks with the same schedule for each server, one active arm at a time.
import { readFileSync } from 'node:fs'
import { execFileSync } from 'node:child_process'
import os from 'node:os'
import { keys, run, save, sessions, urls, school } from './session.mjs'
import { cases, check, request } from './workloads.mjs'
const staging = process.argv.includes('--staging')
const read = (path) => JSON.parse(readFileSync(path))
const preset = staging && read(process.env.EDAYA_BENCH_STAGING_FILE)
const order = (round) => (round % 2 ? [...keys].reverse() : keys)
const now = () => performance.now()
const meta = {
  mode: staging ? 'staging' : 'local',
  started: new Date().toISOString(),
  system: os.platform(),
  cpu: os.cpus()[0].model,
  cores: os.cpus().length,
  memoryGiB: os.totalmem() / 1024 ** 3,
  node: process.version,
}
const result = { meta, blocks: [] }
const filename = run + (staging ? '/staging.json' : '/api.json')
const logBlock = (block) => {
  result.blocks.push(block)
  save(filename, result)
  console.log(
    block.phase,
    block.key,
    block.round,
    block.c,
    block.rows.length,
    'in',
    Math.round(block.elapsed),
    'ms, failed',
    block.rows.filter((r) => r[2] !== 'ok').length,
  )
}
const nSamples = Number(process.env.API_SAMPLES ?? 100)
const levels = staging ? [1] : [1, 10, 50, 100]
const repetitions = staging ? 2 : nSamples >= 40 ? 10 : 4
if (!Number.isSafeInteger(nSamples) || nSamples < 4 || nSamples > 1000)
  throw Error('Invalid sample count')
const count = staging ? 5 : Math.ceil(nSamples / repetitions)
const suite = staging
  ? cases.filter(
      (c) => c.path.startsWith('/core/') && !c.path.includes('/commands/'),
    )
  : cases

async function credentials() {
  if (!staging) return sessions()
  const allowed = {
    ts: 'https://staging.api.edayaplus.com',
    rust: 'https://staging.api-rs.edayaplus.com',
  }
  for (const key of keys)
    for (const role of ['staff', 'teacher', 'guardian']) {
      const actor = preset[key][role]
      if (
        actor.base !== allowed[key] ||
        actor.schoolId !== school ||
        !actor.accessToken ||
        !actor.actorId ||
        actor.kind !== role ||
        actor.year !== '2025-ci'
      )
        throw Error('Expected a staging token for the demo-ci school and role')
    }
  return preset
}

function usage(key) {
  if (staging) return
  try {
    const pid = read(run + '/pids.json')[key]
    const lines = execFileSync('ps', ['-axo', 'pid=,ppid=,time=,rss='], {
      encoding: 'utf8',
    })
      .trim()
      .split('\n')
    const tree = new Set([pid])
    const rows = lines.map((line) => line.trim().split(/\s+/))
    for (let i = 0; i < 3; i++)
      for (const [p, parent] of rows) if (tree.has(+parent)) tree.add(+p)
    let cpu = 0,
      rss = 0
    for (const [p, , t, kb] of rows)
      if (tree.has(+p)) {
        cpu += t.split(':').reduce((a, b) => 60 * a + Number(b), 0)
        rss += Number(kb)
      }
    return rss > 0 ? { cpu, rss: rss / 1024 } : undefined
  } catch {
    return
  }
}

async function block(phase, key, store, round, c, schedule) {
  const rows = []
  const before = phase === 'load' ? usage(key) : null
  const load = os.loadavg()[0]
  let cursor = 0
  const start = now()
  await Promise.all(
    Array.from({ length: c }, async () => {
      for (;;) {
        const j = cursor++
        if (j >= schedule.length) break
        const [test, i] = schedule[j]
        const r = await request(store[key], test, i)
        const mark = r.status === 200 ? check(test.name, r.data, i) : null
        const status =
          r.status !== 200 ? String(r.status) : mark == null ? 'content' : 'ok'
        rows[j] = [
          test.name,
          Math.round(r.ms * 1000) / 1000,
          status,
          r.bytes,
          mark,
        ]
      }
    }),
  )
  const elapsed = now() - start
  const after = before && usage(key)
  const metrics =
    before && after
      ? {
          cpuMs: Math.round((after.cpu - before.cpu) * 1000),
          rssMiB: after.rss,
        }
      : {}
  return { phase, key, round, c, load, elapsed, rows, ...metrics }
}

if (process.argv.includes('--scale')) {
  if (staging) throw Error('Local seed only')
  const sizes = (process.env.SCHOOL_SIZES ?? '30,300').split(',').map(Number)
  const store = await credentials()
  const list = cases.find((c) => c.name === 'Students')
  const search = cases.find((c) => c.name === 'Student search')
  const register = {
    name: 'Register student',
    role: 'staff',
    path: '/core/commands/register-student',
    body: (_, i) => ({
      requestId: 'perf-register-' + i,
      schoolId: school,
      firstName: 'Synthetic',
      lastName: 'Student' + String(i).padStart(5, '0'),
    }),
  }
  const scale = []
  const add = (block) => {
    scale.push(block)
    save(run + '/scale.json', scale)
  }
  let total = 30
  let refreshAt = now() + 120000
  for (const size of sizes) {
    if (!Number.isSafeInteger(size) || size < total || size > 10000)
      throw Error('Invalid size')
    while (total < size) {
      const amount = Math.min(50, size - total)
      const schedule = Array.from({ length: amount }, (_, i) => [
        register,
        i + total,
      ])
      for (const key of order(Math.floor(total / 50))) {
        if (store[key].staff.base !== urls[key]) throw Error('Local scale only')
        const b = await block('register', key, store, total, 1, schedule)
        add(b)
        if (b.rows.some((r) => r[2] !== 'ok'))
          throw Error('Registration failed for ' + key)
      }
      total += amount
      if (now() >= refreshAt) {
        Object.assign(store, await credentials())
        refreshAt = now() + 120000
      }
      console.log('Directory population', total)
    }
    for (const key of keys) {
      const response = await request(store[key], list)
      if (response.data?.total !== size)
        throw Error('Expected ' + size + ' students on ' + key)
    }
    for (let round = 0; round < 4; round++)
      for (const key of order(round)) {
        add(
          await block(
            'size',
            key,
            store,
            size,
            1,
            Array.from({ length: 10 }, (_, i) => [i % 2 ? search : list, i]),
          ),
        )
      }
  }
} else if (process.argv.includes('--mobile')) {
  if (staging) throw Error('Mobile requires local fixtures')
  await credentials()
  const packages =
    (process.env.EDAYA_MOBILE_ROOT ?? '../edaya_mobile') +
    '/.dart_tool/package_config.json'
  const dart = process.env.DART_BIN ?? 'dart'
  const samples = JSON.parse(
    execFileSync(
      dart,
      [
        '--packages=' + packages,
        'benchmarks/mobile.dart',
        run + '/private.json',
        process.env.MOBILE_PAIRS ?? '40',
      ],
      { encoding: 'utf8', timeout: 300000 },
    ),
  )
  save(run + '/mobile.json', samples)
  console.log(
    'Dart journeys',
    samples.length,
    'failed',
    samples.filter((r) => r.status !== 'ok').length,
  )
} else {
  let store = await credentials()
  const warm = []
  for (const key of keys) {
    const w = await block(
      'warmup',
      key,
      store,
      0,
      1,
      suite.map((test) => [test, -1]),
    )
    warm.push(w)
    console.log(
      key,
      'preflight',
      w.rows.map(([n, , s, , m]) => n + ' ' + (s === 'ok' ? m : s)).join(', '),
    )
  }
  result.preflight = warm
  if (warm.some((b) => b.rows.some((r) => r[2] !== 'ok')))
    throw Error('Invalid preflight')
  for (let round = 0; round < repetitions; round++) {
    if (round) store = await credentials()
    const schedule = []
    for (let i = 0; i < count; i++)
      for (let j = 0; j < suite.length; j++)
        schedule.push([
          suite[(i + j + round) % suite.length],
          round * count + i,
        ])
    for (const key of order(round))
      logBlock(await block('api', key, store, round, 1, schedule))
  }
  if (!staging) {
    const mix = [
      'Students',
      'Teachers',
      'Guardians',
      'Student search',
      'Assignments',
      'Roster',
      'Children',
      'Permissions',
    ]
    result.mix = mix
    for (const c of levels)
      for (let round = 0; round < 2; round++) {
        store = await credentials()
        const n = Math.max(80, Math.ceil((c * 2) / 8) * 8)
        const schedule = Array.from({ length: n }, (_, i) => [
          cases.find((t) => t.name === mix[i % mix.length]),
          i,
        ])
        for (const key of order(round))
          logBlock(await block('load', key, store, round, c, schedule))
      }
  }
  meta.finished = new Date().toISOString()
  save(filename, result)
}
