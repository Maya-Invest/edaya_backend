import assert from 'node:assert/strict'
import type { createSchoolClient } from '../../edaya_frontend/.generated/api-client/src/index'
type Client = ReturnType<typeof createSchoolClient>

export async function preferences(
  staff: Client,
  teacher: Client,
  guardian: Client,
  delivered: (address: string) => string | undefined,
) {
  const g = guardian.authorization,
    t = teacher.authorization
  const fresh = await g.getBusinessPreferences()
  assert.deepEqual(fresh, {
    emailSource: 'use_sign_in',
    phoneSource: 'use_sign_in',
    customEmail: null,
    customPhone: null,
    emailEnabled: true,
    phoneEnabled: false,
    pushEnabled: false,
    phoneMethod: 'school_default',
    primaryEmail: 'test-user@example.com',
    primaryPhone: null,
    methods: [],
    defaultMethod: 'sms',
  })
  await assert.rejects(staff.authorization.getBusinessPreferences(), {
    status: 403,
  })
  await assert.rejects(g.updateBusinessPreferences({ emailSource: 'custom' }), {
    status: 409,
    code: 'verification_required',
  })
  await assert.rejects(
    g.updateBusinessPreferences({ phoneSource: 'use_sign_in' }),
    { status: 409, code: 'messaging_primary_required' },
  )
  await assert.rejects(
    g.updateBusinessPreferences({ phoneMethod: 'whatsapp' }),
    { status: 409, code: 'method_unavailable' },
  )
  await assert.rejects(
    g.startBusinessContact({ kind: 'phone', value: 'invalid', locale: 'fr' }),
    { status: 409, code: 'invalid_contact' },
  )
  const updated = await g.updateBusinessPreferences({
    locale: 'en',
    pushEnabled: true,
  })
  assert.deepEqual(updated, { ...fresh, locale: 'en', pushEnabled: true })
  const start = {
    kind: 'email' as const,
    value: '  School.Messaging@example.test ',
    locale: 'fr' as const,
  }
  const challenge = await g.startBusinessContact(start)
  assert.deepEqual(Object.keys(challenge), ['challenge'])
  const destination = 'school.messaging@example.test'
  const code = delivered(destination)
  assert.ok(code && /^\d{6}$/.test(code))
  const proof = { ...challenge, code }
  await assert.rejects(g.startBusinessContact(start), { code: 'rate_limited' })
  await assert.rejects(t.startBusinessContact(start), { code: 'rate_limited' })
  await assert.rejects(t.confirmBusinessContact(proof), {
    code: 'invalid_code',
  })
  await assert.rejects(
    g.confirmBusinessContact({
      ...challenge,
      code: code === '999999' ? '000000' : '999999',
    }),
    { code: 'invalid_code' },
  )
  const verified = await g.confirmBusinessContact(proof)
  assert.deepEqual(verified, {
    ...updated,
    customEmail: destination,
    emailSource: 'custom',
  })
  await assert.rejects(g.confirmBusinessContact(proof), {
    code: 'invalid_code',
  })
  assert.deepEqual(await g.getBusinessPreferences(), verified)
  assert.equal((await t.getBusinessPreferences()).customEmail, null)
  const device = {
    appId: 'guardian' as const,
    installationId: 'install-one',
    provider: 'fcm' as const,
  }
  const registration = { ...device, token: ' first ' }
  await assert.rejects(teacher.commands.registerPushDevice(registration), {
    code: 'PUSH_DEVICE_PROFILE_MISMATCH',
  })
  for (const token of ['first', 'second', 'second']) {
    assert.deepEqual(
      await guardian.commands.registerPushDevice({ ...registration, token }),
      { message: 'register-push-device completed' },
    )
  }
  await teacher.commands.unregisterPushDevice(device)
  assert.deepEqual(await guardian.commands.unregisterPushDevice(device), {
    message: 'unregister-push-device completed',
  })
  await guardian.commands.unregisterPushDevice(device)
  console.log(
    'PASS profile messaging defaults, private verification, quota, account isolation, replay and push device rotation',
  )
}
