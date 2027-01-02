// Offline only. Verify a proposed sequence against the actual Rust release plans.
// A successful simulation is never a receipt for an operation or an approval.
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { pathToFileURL } from 'node:url'

const environments = {
  staging: ['https://staging.api.edayaplus.com', 'edaya-staging-api', 'edaya-staging'],
  production: ['https://api.edayaplus.com', 'edaya-production-rs-v2', 'edaya-production-rs-v2'],
}

function plans(target) {
  assert.ok(Object.hasOwn(environments, target), 'Unknown environment')
  const [api, worker, bucket] = environments[target]
  const source = JSON.parse(readFileSync(`apps/cloudflare/wrangler.${target}.jsonc`))
  assert.ok(!source.routes && !source.route && !source.workers_dev && !source.preview_urls)
  const result = {}
  for (const phase of ['paused', 'api', 'active']) {
    const plan = JSON.parse(execFileSync('target/debug/xtask', ['plan', target], {
      env: { EDAYA_RELEASE_PHASE: phase },
    }))
    assert.equal(plan.environment, target)
    assert.equal(plan.worker, worker)
    assert.equal(plan.resources.FILES.name, bucket)
    assert.equal(plan.routeChange, false)
    for (const address of [plan.publicOrigin, plan.issuer, plan.audience]) assert.equal(address, api)
    assert.deepEqual(plan.paused, {
      api: String(phase === 'paused'),
      scheduler: String(phase !== 'active'),
      jobs: String(phase !== 'active'),
    })
    result[phase] = plan
    assert.deepEqual(plan.resources, result.paused.resources, 'Phase switched stores')
  }
  return result
}

export function rehearse(target, events) {
  const config = plans(target)
  const expected = ['close', 'drain', 'pause', 'transfer', 'probe', 'api', 'sign-in', 'active']
  const receipt = { simulation: true, target, worker: config.paused.worker, events }
  const transfer = expected.indexOf('transfer')
  const plan = [...events]
  for (const [index, event] of expected.entries()) {
    assert.equal(plan.shift(), event, 'Unsafe, repeated or missing step')
    if (index < transfer) continue
    // Even paused discovery may initialize storage. Recovery decisions
    // after that point must preserve the candidate and its queues.
    if (index === transfer && plan[0] === 'no-effects-verified') {
      assert.deepEqual(plan, ['no-effects-verified', 'restore-approved'])
      return { ...receipt, result: 'previous-route' }
    }
    if (plan[0] === 'uncertain') plan.shift()
    else if (plan[0] !== 'pause') continue
    assert.deepEqual(plan, ['pause', 'reconcile'])
    return { ...receipt, result: 'hold-rust' }
  }
  assert.deepEqual(plan, [])
  return { ...receipt, result: 'active' }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [target, ...events] = process.argv.slice(2)
  console.log(JSON.stringify(rehearse(target, events)))
}
