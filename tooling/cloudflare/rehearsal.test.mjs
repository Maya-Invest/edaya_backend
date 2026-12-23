import assert from 'node:assert/strict'
import { test } from 'node:test'
import { rehearse } from './rehearsal.mjs'

const switchOver = ['close', 'drain', 'pause', 'transfer']
const open = [...switchOver, 'probe', 'api', 'sign-in', 'active']

test('both environments can transfer exactly once with one writer', () => {
  for (const env of ['staging', 'production']) {
    assert.equal(rehearse(env, open).result, 'active')
    for (const step of open) {
      assert.throws(() => rehearse(env, open.filter(value => value !== step)))
    }
    assert.throws(() => rehearse(env, [...switchOver, 'transfer']))
  }
})

test('an approved route restore requires proof that no write or send was possible', () => {
  for (const env of ['staging', 'production']) {
    const proof = ['no-effects-verified', 'restore-approved']
    assert.equal(rehearse(env, [...switchOver, ...proof]).result, 'previous-route')
    assert.throws(() => rehearse(env, [...switchOver, 'restore-approved']))
    for (const stop of [['uncertain'], ['probe'], ['probe', 'api', 'sign-in']]) {
      const failed = [...switchOver, ...stop]
      assert.throws(() => rehearse(env, [...failed, ...proof]))
      assert.throws(() => rehearse(env, [...failed, 'pause', 'restore-approved']))
      assert.equal(rehearse(env, [...failed, 'pause', 'reconcile']).result, 'hold-rust')
    }
  }
})
