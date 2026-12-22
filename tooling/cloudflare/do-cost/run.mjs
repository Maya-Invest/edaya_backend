import { readFileSync, writeFileSync } from 'node:fs'
import { parseArgs } from 'node:util'
import { scenarios, simulate, comparison } from './model.mjs'

const read = name => readFileSync(new URL(name, import.meta.url), 'utf8')
const fixture = JSON.parse(read('fixture.json'))
const replicated = JSON.parse(read('replicated.json'))
const { values } = parseArgs({ options: {
  scenario: { type: 'string', default: 'Baseline' },
  config: { type: 'string' }, html: { type: 'string' },
  json: { type: 'boolean' }, help: { type: 'boolean' },
} })
if (values.help) {
  console.log('node tooling/cloudflare/do-cost/run.mjs [--scenario NAME] [--config overrides.json] [--json] [--html output.html]')
  console.log(Object.keys(scenarios).join(' | '))
  process.exit()
}
if (!Object.hasOwn(scenarios, values.scenario)) throw Error('Unknown scenario. See --help.')
const preset = scenarios[values.scenario]
const file = values.config ? JSON.parse(readFileSync(values.config)) : {}
const config = file?.inputs ?? file
if (!config || typeof config !== 'object' || Array.isArray(config)) throw Error('Expected a JSON object')
if ('mix' in config && (!config.mix || typeof config.mix !== 'object' || Array.isArray(config.mix)))
  throw Error('Expected an operation mix object')
const result = simulate(fixture, { ...preset, ...config, mix: { ...preset.mix, ...config.mix } })
result.comparison = comparison(replicated, result)
if (values.html) {
  const initial = JSON.stringify({ fixture, replicated, start: result.inputs, scenario: values.scenario })
  const script = `${read('model.mjs')}\nconst { fixture, replicated, start, scenario } = ${initial}\n${read('dashboard.mjs')}`
  writeFileSync(values.html, read('dashboard.html.in').replace('/* SIMULATOR */', () => script))
}
if (values.json) {
  console.log(JSON.stringify(result, null, 2))
} else {
  const fmt = n => n.toLocaleString('en-US', { maximumFractionDigits: 3 })
  console.log(`EDaya · ${values.scenario} · estimated USD/month · Workers Paid`)
  console.log(`${fmt(result.dau)} daily active accounts · ${fmt(result.api)} monthly API calls`)
  console.log(`${result.roster.basis} · ${fmt(result.workloads['Open thread'].volume)} new threads · ${fmt(result.roster.threadWrites)} Conversation writes per opening before multipliers`)
  console.table(Object.entries(result.cost.lines).map(([meter, line]) => ({
    meter, usage: fmt(line.used), included: fmt(line.included), USD: line.usd,
  })))
  console.log(`DO overage $${fmt(result.cost.usd)} · With shared plan $${fmt(result.cost.withPlan)} · DO per school $${fmt(result.perSchool)}`)
  console.log(`With roster replication $${fmt(result.comparison.previousUsd)} · Monthly savings $${fmt(result.comparison.savingsUsd)}`)
  console.table(Object.entries(result.byClass).map(([name, r]) => ({
    name, requests: fmt(r.requests), reads: fmt(r.reads), writes: fmt(r.writes),
    'GB-month': fmt(r.storage), 'Peak RPS per object': fmt(r.peakRps), 'Allocated USD': fmt(r.allocatedUsd),
  })))
  for (const message of result.warnings) console.warn(message)
}
