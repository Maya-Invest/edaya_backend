// Reduce --do-storage runs to the observed database sizes and thread startup work.
import { readFileSync } from 'node:fs'
import assert from 'node:assert/strict'

const cohorts = {}
function counters(sample) {
  assert.ok(sample.SchoolNotifications.calls >= 2, 'Missing authorization or release')
  return Object.fromEntries(Object.entries(sample).map(([name, {calls, reads, writes}]) => {
    assert.ok([calls, reads, writes].every(n => Number.isSafeInteger(n) && n >= 0))
    return [name, [calls, reads, writes]]
  }))
}
let registration, limiterBytes
for (const students of [30, 300, 1500]) {
  cohorts[students] = {}
  for (const years of [1, 5]) {
    const { registration: signup, limiter, ...samples } = JSON.parse(
      readFileSync(`.local/bench/do-storage-${students}-${years}.json`))
    registration ??= signup
    limiterBytes ??= limiter.maxBytes
    assert.deepEqual(signup, registration)
    assert.equal(limiter.maxBytes, limiterBytes)
    const bytes = {}
    for (const name of ['School', 'SchoolYear', 'SchoolFinance', 'SchoolNotifications', 'SchoolAnalytics', 'Conversation']) {
      const sizes = Object.values(samples).map(sample => sample[name]?.maxBytes ?? 0)
      bytes[name] = Math.max(...sizes)
      assert.ok(Number.isSafeInteger(bytes[name]) && bytes[name] > 0, name)
    }
    const second = samples['Second thread']
    const first = samples['Open thread'].Conversation
    // Ignore one-time alarm and schema work on the shared owners.
    assert.equal(first.maxBytes, second.Conversation.maxBytes)
    const opening = counters(second)
    const reading = counters(samples['Warm thread'])
    assert.equal(reading.Conversation[2], 0)
    cohorts[students][years] = { bytes, opening, reading }
  }
}
export const storage = { registration, limiterBytes, cohorts }
