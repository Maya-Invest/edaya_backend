import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { bill, prices, scenarios, simulate, weights, comparison } from './model.mjs'
import fixture from './fixture.json' with { type: 'json' }

import replicated from './replicated.json' with { type: 'json' }

const run = params => simulate(fixture, params)
const close = (a, b) => assert.ok(Math.abs(a - b) <= 1e-12 * Math.max(1, Math.abs(b)), `${a} != ${b}`)

test('allowances are pooled and excess rounds up in each billing unit', () => {
  const included = Object.fromEntries(Object.entries(prices).map(([key, [n]]) => [key, n]))
  assert.equal(bill(included).usd, 0)
  assert.equal(bill(included).withPlan, 5)
  for (const [key, [n, unit, rate]] of Object.entries(prices)) {
    assert.equal(bill({ ...included, [key]: n + 0.5 }).usd, rate)
    assert.equal(bill({ ...included, [key]: n + unit }).usd, rate)
    assert.equal(bill({ ...included, [key]: n + unit + 1 }).usd, rate * 2)
  }
  // Cloudflare pricing examples 1 and 2, excluding SQLite activity.
  assert.equal(bill({ ...included, requests: 1.5e6, duration: 128000 }).withPlan, 5.15)
  assert.equal(bill({ ...included, requests: 3750000, duration: 11059200 }).withPlan, 142.95)
})

test('matches production bindings and measured receiver counters', () => {
  const cfg = JSON.parse(readFileSync(new URL('../../../apps/cloudflare/wrangler.production.jsonc', import.meta.url)))
  assert.deepEqual(Object.keys(run().byClass).sort(), cfg.durable_objects.bindings.map(b => b.class_name).sort())
  assert.deepEqual(Object.keys(fixture.operations).sort(), Object.keys(weights).sort())
  assert.equal(Object.keys(weights).length, 23)
  assert.equal(run().workloads.Roster.requests, 2 * run().workloads.Roster.volume)
  for (const [name, receivers] of Object.entries(fixture.operations)) {
    assert.ok(receivers.Account)
    for (const owner of Object.keys(receivers)) assert.ok(fixture.bytes[owner] > 0, name)
  }
})

test('reproduces the cutover workload and accounts for the full bill', () => {
  const r = run()
  assert.equal(r.dau, 45000)
  assert.equal(r.api, 60390000)
  close(r.peakRps, 2745000 * 26 / 28800)
  close(run({ refreshes: 0 }).byClass.SchoolYear.peakRps, r.peakRps * 0.63 * 0.1 * 0.95)
  close(r.usage.duration, r.usage.requests * 0.01 * 0.128)
  for (const preset of Object.values(scenarios)) {
    const { usage, byClass, cost, workloads } = run(preset)
    for (const key of ['requests', 'reads', 'writes'])
      close(Object.values(workloads).reduce((sum, row) => sum + row[key], 0), usage[key])
    close(Object.values(byClass).reduce((sum, row) => sum + row.allocatedUsd, 0), cost.usd)
  }
})

test('concentration affects peak, retention affects storage, retries affect calls', () => {
  const scale = run({ schools: 1000 })
  const uniform = run({ schools: 1000, share: 0 })
  assert.equal(scale.cost.usd, uniform.cost.usd)
  assert.ok(scale.warnings.some(w => w.includes('SchoolYear')))
  assert.equal(uniform.warnings.length, 0)
  const enlarged = run({ storageFactor: 10, classes: { School: { size: 30 } } })
  assert.ok(enlarged.byClass.School.gb > 10)
  assert.deepEqual(enlarged.warnings, ['School reaches the SQLite size limit.'])
  assert.equal(run({ years: 50 }).byClass.SchoolYear.objects, 5000)
  close(run({ retries: 10 }).usage.requests, 1.1 * run().usage.requests)
})

test('no active days retains storage and scheduled work, with no public traffic', () => {
  const r = run({ days: 0 })
  assert.equal(r.api, 0)
  assert.equal(r.perActiveDay, null)
  assert.equal(r.usage.requests, 30 * 24 * 12 * 3)
  assert.ok(r.usage.storage > 5)
  assert.equal(r.peakRps, 0)
  assert.ok(Object.values(r.byClass).every(row => Number.isFinite(row.allocatedUsd)))
})

test('rejects unknown keys, invalid numbers, percentages and empty mixes', () => {
  for (const bad of [{ school: 1 }, { schools: 1.5 }, { hours: 0 }, { active: 101 },
    { days: -1 }, { ms: Infinity }, { mix: { typo: 2 } }, { mix: null },
    { mix: Object.fromEntries(Object.keys(weights).map(name => [name, 0])) }])
    assert.throws(() => run(bad))
})

test('each class accounts for its requests, reads and writes by operation', () => {
  const { byClass } = run()
  for (const row of Object.values(byClass)) {
    for (const key of ['requests', 'reads', 'writes'])
      close(Object.values(row.sources).reduce((sum, source) => sum + source[key], 0), row[key])
  }
})

test('class multipliers affect only the selected load, with reusable settings', () => {
  const base = run()
  const result = run({ classes: { SchoolYear: { traffic: 2, size: 1.5, time: 0.8 } } })
  const before = base.byClass.SchoolYear, after = result.byClass.SchoolYear
  assert.equal(result.api, base.api)
  assert.equal(after.objects, before.objects)
  close(after.requests, before.requests * 2)
  close(after.peakRps, before.peakRps * 2)
  close(after.storage, before.storage * 1.5)
  close(after.duration, before.duration * 1.6)
  close(result.usage.reads, base.usage.reads + before.reads)
  close(result.usage.writes, base.usage.writes + before.writes)
  assert.deepEqual(result.byClass.Account.sources, base.byClass.Account.sources)
  assert.deepEqual(run(result.inputs), result)
  for (const classes of [null, { typo: {} }, { Account: { size: -1 } }, { Account: { typo: 1 } }])
    assert.throws(() => run({ classes }))
})

test('standalone dashboard embeds the current model, fixture and controls', () => {
  const read = file => readFileSync(new URL(file, import.meta.url), 'utf8')
  const html = read('dashboard.html')
  for (const source of ['model.mjs', 'dashboard.mjs']) assert.ok(html.includes(read(source)))
  assert.ok(html.includes(JSON.stringify(fixture)))
  assert.equal(html.slice(0, html.indexOf('<script')), read('dashboard.html.in').split('<script')[0])
  assert.ok(html.indexOf('id="summary"') > html.indexOf('id="objects"'))
})

test('thread storage stays independent of roster size and every action checks the inbox', () => {
  for (const [students, series] of Object.entries(fixture.storage.cohorts)) {
    for (const [years, sample] of Object.entries(series)) {
      const r = run({ students: Number(students), years: Number(years) })
      assert.equal(r.roster.basis, 'Measured roster')
      for (const [name, bytes] of Object.entries(sample.bytes))
        close(r.byClass[name].gb * 1e9, bytes)
      const thread = r.byClass.Conversation
      assert.equal(sample.bytes.Conversation, fixture.storage.cohorts[30][1].bytes.Conversation)
      assert.equal(sample.opening.Conversation[2], fixture.storage.cohorts[30][1].opening.Conversation[2])
      for (const [key, rows] of [['Open thread', sample.opening], ['Thread', sample.reading]]) {
        assert.ok(rows.SchoolNotifications[0] >= 2)
        for (const [owner, counters] of Object.entries(rows)) {
          for (const [i, metric] of ['requests', 'reads', 'writes'].entries())
            close(r.byClass[owner].sources[key][metric], counters[i] * r.workloads[key].volume)
        }
      }
      assert.equal(thread.sources.Thread.writes, 0)
      close(thread.objects, r.students * 0.1 + r.workloads['Open thread'].volume / 2)
      close(thread.storage, thread.gb * thread.objects)
    }
  }
})

test('sizes interpolate across both dimensions and flag extrapolation', () => {
  const mid = run({ students: 900, years: 3 })
  const sizes = [300, 1500].flatMap(n => [1, 5].map(y => fixture.storage.cohorts[n][y].bytes.Conversation))
  close(mid.byClass.Conversation.gb * 1e9, sizes.reduce((a, b) => a + b) / 4)
  assert.equal(mid.roster.basis, 'Interpolated roster')
  assert.equal(run({ years: 6 }).roster.basis, 'Outside measured range')
  assert.equal(run({ students: 1 }).roster.bytes.Conversation, run({ students: 30 }).roster.bytes.Conversation)
  assert.equal(run({ students: 10000 }).byClass.Conversation.gb, run().byClass.Conversation.gb)
})

test('identifier count changes stored data independently of SQL activity', () => {
  const r = run(), legacy = run({ identifiers: 2 })
  close(r.usage.storage - legacy.usage.storage, 3 * r.accounts * fixture.bytes.Identifier / 1e9)
  assert.equal(r.usage.writes, legacy.usage.writes)
  const noNew = run({ mix: { 'Open thread': 0 } })
  assert.equal(noNew.byClass.Conversation.writes, 0)
  assert.ok(noNew.byClass.Conversation.storage > 0)
  assert.equal(run({ storageFactor: 0 }).usage.writes, r.usage.writes)
})

test('savings compare two pooled bills using the same settings', () => {
  assert.equal(simulate(replicated).cost.usd, 5909.95)
  for (const config of [...Object.values(scenarios), { calls: 0, storageFactor: 0 }]) {
    const current = run(config), previous = simulate(replicated, config)
    const delta = comparison(replicated, current)
    close(delta.savingsUsd, previous.cost.usd - current.cost.usd)
    assert.equal(delta.previousUsage.storage, previous.usage.storage)
    if (previous.cost.usd === 0) assert.equal(delta.savingsPercent, null)
  }
})
