import test from 'node:test'
import assert from 'node:assert/strict'
import { stats, summarize } from './statistics.mjs'
import { check } from './workloads.mjs'

test('nearest ranks exclude failed requests, preserve their counts and expose payload medians', () => {
  const ok = Array.from({ length: 100 }, (_, i) => [
    'x',
    100 - i,
    'ok',
    2 * i,
    3,
  ])
  const s = stats([
    ...ok,
    ['x', 1, '403', 300, null],
    ['x', 1, 'content', 100, null],
  ])
  assert.deepEqual([s.ok, s.p50, s.p95, s.p99, s.bytes], [100, 50.5, 95, 99, 99])
  assert.deepEqual(s.errors, { 403: 1, content: 1 })
  assert.equal(stats(ok.slice(1)).p99, null)
  assert.equal(stats([['x', 0, 'TimeoutError']]).p50, null)
})
test('mixed throughput uses only successful sends over all elapsed time', () => {
  const block = {
    key: 'rust',
    phase: 'load',
    load: 1,
    c: 10,
    elapsed: 1000,
    rows: [
      ['x', 5, 'ok'],
      ['x', 1, '401'],
    ],
  }
  const result = summarize({
    api: { blocks: [block, { ...block, elapsed: 3000 }] },
  })
  assert.equal(result.load[0].rust.rps, 0.5)
  assert.equal(result.load[0].rust.failed, 2)
})
test('missing and empty result guards', () => {
  assert.equal(check('Students', { rows: [], total: 30 }), null)
  assert.equal(check('Roster', { students: Array(6) }), 6)
  assert.equal(
    check('Teacher edit', { id: 'ci-t1', phone: '0102030406' }, 1),
    null,
  )
  assert.equal(check('Session restore', {}), null)
})

test('a missing screen does not become a fast sample or shift the paired rounds', () => {
  const summary = summarize({
    api: { blocks: [] },
    web: {
      samples: [
        { key: 'ts', name: 'Dashboard', status: 'ok', ms: 120 },
        { key: 'ts', name: 'Teachers', status: 'ok', ms: 90 },
        { key: 'rust', name: 'Dashboard', status: 'TimeoutError', ms: 20000 },
        { key: 'ts', name: 'Dashboard', status: 'ok', ms: 110 },
        { key: 'rust', name: 'Dashboard', status: 'ok', ms: 150 },
      ],
    },
  })
  const dashboard = summary.web[0]
  assert.deepEqual(dashboard.ts.medians, [120, 110])
  assert.deepEqual(dashboard.rust.medians, [null, 150])
  assert.equal(dashboard.rust.failed, 1)
  assert.equal(dashboard.rust.p50, 150)
})
