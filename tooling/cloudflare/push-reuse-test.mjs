// Local comparison only. Run push-test.mjs separately for the Rust Worker and
// persisted delivery outcomes. This Worker exercises preparation before signing.
import assert from 'node:assert/strict'
import { generateKeyPairSync, randomUUID } from 'node:crypto'
import { resolve } from 'node:path'
import { Miniflare, Response, convertV4MiniflareOptions } from 'miniflare'
import { checkAssertion } from './push-assertion.mjs'

const keys = [0, 1].map(() => generateKeyPairSync('rsa', { modulusLength: 2048 }))
const issued = new Map()
const deliveries = new Set()
let current, barrier
let tokens, sends
const mf = new Miniflare(convertV4MiniflareOptions({
  cf: false, host: '127.0.0.1',
  workers: [{
    name: 'push-reuse', compatibilityDate: '2025-01-01',
    modules: [{ type: 'ESModule', path: resolve('tooling/cloudflare/push-reuse-worker.mjs') }],
    bindings: { KEYS: JSON.stringify(keys.map(k => k.privateKey.export({ format: 'jwk' }))) },
    outboundService: async req => {
      const { at, project, issuer, key, failure } = current
      assert.equal(req.method, 'POST')
      if (req.url === 'https://oauth2.googleapis.com/token') {
        tokens++
        assert.equal(await checkAssertion(req, keys[key].publicKey, issuer), at)
        // Hold OAuth replies until all four independent events have arrived.
        if (barrier) {
          if (tokens === current.ids.length) barrier.resolve()
          await barrier.promise
        }
        if (failure === 'oauth') return Response.json({}, { status: 503 })
        const token = randomUUID()
        issued.set(token, { project, issuer, key, expires: at + 3600 })
        return Response.json({ access_token: token, expires_in: 3600 })
      }
      sends++
      assert.equal(req.url, 'https://fcm.googleapis.com/v1/projects/' + project + '/messages:send')
      const grant = issued.get(req.headers.get('authorization')?.slice(7))
      assert.ok(grant && grant.project === project && grant.key === key &&
        grant.issuer === issuer && grant.expires > at)
      const { message } = await req.json()
      assert.ok(current.ids.includes(message.data.deliveryId) && !deliveries.has(message.data.deliveryId))
      deliveries.add(message.data.deliveryId)
      const headers = failure === 'lost' ? { 'x-fixture-drop': 'yes' } : {}
      return Response.json({ name: 'projects/fixture/messages/1' }, { headers })
    },
  }],
}))

try {
  for (const reuse of [false, true]) {
    const totals = { signatures: 0, tokens: 0, sends: 0, accepted: 0, retry: 0, uncertain: 0 }
    const mode = reuse ? 'JS reuse' : 'JS fresh'
    async function run(name, seconds, count, expectedCalls, options = {}) {
      const { key = 0, project = 'fixture', issuer = 'service@example.test', failure, concurrent } = options
      tokens = sends = 0
      const prefix = name === 'explicit-retry' ? 'failed-refresh' : name
      const ids = Array.from({ length: count }, (_, i) => [reuse, prefix, i].join('-'))
      const input = { at: 1700000000 + seconds, project, issuer, key, reuse }
      current = { ...input, ids, failure }
      let signatures = 0
      const outcomes = []
      async function dispatch(batch) {
        const response = await mf.dispatchFetch('https://fixture.invalid/', {
          method: 'POST', body: JSON.stringify({ ...input, ids: batch }),
        })
        assert.equal(response.status, 200)
        const result = await response.json()
        signatures += result.signatures
        outcomes.push(...result.outcomes)
      }
      if (options.parallel) {
        barrier = Promise.withResolvers()
        const timer = setTimeout(barrier.resolve, 5000)
        try {
          await Promise.all(ids.map(id => dispatch([id])))
        } finally {
          clearTimeout(timer)
          barrier = undefined
        }
      } else if (concurrent) await dispatch(ids)
      else for (const id of ids) await dispatch([id])
      const outcome = failure === 'oauth' ? 'retry' : failure === 'lost' ? 'uncertain' : 'accepted'
      assert.deepEqual(outcomes, Array(count).fill(outcome), name)
      const calls = reuse ? expectedCalls : count
      assert.deepEqual([signatures, tokens, sends], [calls, calls, failure === 'oauth' ? 0 : count], name)
      for (const id of ids) assert.equal(deliveries.has(id), failure !== 'oauth', name)
      const row = { signatures, tokens, sends, [outcome]: count }
      for (const [metric, value] of Object.entries(row)) totals[metric] += value
      console.log(mode, name, row)
    }
    await run('cold', 0, 1, 1)
    await run('warm', 1, 4, 0)
    await run('concurrent', 2, 4, 0, { concurrent: true })
    await run('before-refresh', 3539, 1, 0)
    await run('refresh', 3540, 4, 1, { concurrent: true })
    await run('project-change', 3541, 1, 1, { project: 'other' })
    await run('issuer-change', 3542, 1, 1, { issuer: 'other@example.test' })
    await run('key-rotation', 3543, 1, 1, { key: 1 })
    await run('rotated-warm', 3544, 1, 0, { key: 1 })
    await run('failed-refresh', 7083, 4, 1, { key: 1, concurrent: true, failure: 'oauth' })
    await run('explicit-retry', 7093, 4, 1, { key: 1, concurrent: true })
    await run('lost-send', 7094, 1, 0, { key: 1, failure: 'lost' })
    await run('independent-refresh', 10633, 4, 4, { key: 1, parallel: true })
    console.log(mode, 'total', JSON.stringify(totals))
  }
} finally {
  await mf.dispose()
}
