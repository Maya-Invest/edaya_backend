import assert from 'node:assert/strict'
import type { createSchoolClient } from '../../edaya_frontend/.generated/api-client/src/index'
import {
  encodeS2sApiKey,
  parseBearerS2sKey,
} from '../../edaya_backend/package/domain-authorization/src/service-accounts/api-key-crypto'

type Platform = ReturnType<typeof createSchoolClient>['platformUsers']
export async function integrations(op: Platform, limited: Platform) {
  const conflict = (code: string) => (error: any) =>
    error.status === 409 && error.body?.code === code
  const create = {
    requestId: 'new',
    schoolId: 'eden',
    clientId: 'roster-bridge',
    accessClass: 'read' as const,
    actionScopes: ['STUDENT_READ' as const, 'STUDENT_READ' as const],
    expiresAt: null,
  }
  await assert.rejects(limited.listIntegrations({}), { status: 403 })
  await assert.rejects(limited.createIntegration(create), { status: 403 })
  await assert.rejects(
    op.createIntegration({ ...create, clientId: 'EDAYA-SPARK' }),
    conflict('SPARK_CREDENTIAL_HANDOFF_BLOCKED'),
  )
  await assert.rejects(
    op.createIntegration({ ...create, schoolId: 'paused' }),
    conflict('SCHOOL_SUSPENDED'),
  )
  await assert.rejects(
    op.createIntegration({ ...create, actionScopes: ['STUDENT_CREATE'] }),
    { status: 403 },
  )
  await assert.rejects(
    op.createIntegration({
      ...create,
      actionScopes: ['PLATFORM_USER_MANAGE'],
      accessClass: 'write',
    }),
    { status: 403 },
  )
  await assert.rejects(
    op.createIntegration({ ...create, expiresAt: '2021-01-01T00:00:00.000Z' }),
    conflict('S2S_EXPIRY_INVALID'),
  )
  const { apiKey, ...client } = await op.createIntegration(create)
  assert.equal(parseBearerS2sKey('Bearer ' + apiKey), apiKey)
  assert.equal(encodeS2sApiKey(apiKey).prefix, client.keyPrefix)
  assert.equal(client.revision, 1)
  assert.deepEqual(client.actionScopes, ['STUDENT_READ'])
  assert.equal(client.isActive, true)
  await assert.rejects(
    op.createIntegration(create),
    conflict('SECRET_ALREADY_DISPLAYED'),
  )
  await assert.rejects(
    op.createIntegration({ ...create, requestId: 'duplicate' }),
    conflict('S2S_CLIENT_ID_CONFLICT'),
  )
  assert.deepEqual(await op.listIntegrations({ schoolId: 'eden' }), {
    items: [client],
    offset: 0,
  })
  assert.deepEqual(await op.listIntegrations({ schoolId: 'other' }), {
    items: [],
    offset: 0,
  })
  const reason = 'New roster scope'
  const edit = {
    id: client.id,
    revision: 1,
    requestId: 'edit',
    actionScopes: ['STUDENT_CREATE' as const],
    accessClass: 'write' as const,
    reason,
    expiresAt: null,
  }
  const updated = await op.updateIntegration(edit)
  assert.equal(updated.revision, 2)
  assert.deepEqual(await op.updateIntegration(edit), updated)
  const rotation = { requestId: 'rotate', id: client.id, reason, revision: 1 }
  await assert.rejects(
    op.rotateIntegration(rotation),
    conflict('ADMIN_REVISION_CONFLICT'),
  )
  rotation.revision = 2
  const { apiKey: second, ...rotated } = await op.rotateIntegration(rotation)
  assert.equal(encodeS2sApiKey(second).prefix, rotated.keyPrefix)
  assert.notEqual(second, apiKey)
  await assert.rejects(
    op.rotateIntegration(rotation),
    conflict('SECRET_ALREADY_DISPLAYED'),
  )
  const revoke = {
    requestId: 'revoke',
    id: client.id,
    reason: 'Finished',
    revision: 3,
  }
  const revoked = await op.revokeIntegration(revoke)
  assert.deepEqual(await op.revokeIntegration(revoke), revoked)
  assert.equal(revoked.isActive, false)
  assert.equal(revoked.revision, 4)
  await assert.rejects(
    op.updateIntegration({ ...edit, requestId: 'reactivate', revision: 4 }),
    conflict('S2S_CLIENT_REVOKED'),
  )
  await assert.rejects(
    op.rotateIntegration({ ...rotation, requestId: 'inactive', revision: 4 }),
    conflict('S2S_CLIENT_INACTIVE'),
  )
  assert.deepEqual((await op.listIntegrations({})).items, [revoked])
  const audit = await op.listActivity({
    schoolId: 'eden',
    action: 'platform.integration.rotate',
  })
  assert.equal(audit.items.length, 1)
  assert.equal(audit.items[0].reason, null)
  assert.ok(
    !JSON.stringify([audit, client, updated, rotated, revoked]).includes(
      apiKey,
    ),
  )
  console.log(
    'PASS integration scopes, single-display secrets, key format, replay, stale revisions, rotation and revocation',
  )
}
