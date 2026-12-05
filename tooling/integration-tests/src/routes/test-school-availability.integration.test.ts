import type { ActorMetadata } from '@edaya/authorization'
import { ActorAssuranceLevel, createS2sActorMetadata, createStaffActorMetadata } from '@edaya/authorization'
import { School, StaffMember } from '@edaya/core'
import { expect, test } from 'bun:test'
import { createCoreRouteTestApp } from '../support/api-route-harness'

test('suspension denies human and S2S business requests; scoped availability and current-owner support survive', async () => {
  const owner = createStaffActorMetadata({ schoolId: 'paused', staffMemberId: 'owner-staff', subjectId: 'owner', requestId: 'request', authenticatedAt: new Date(), assuranceLevel: ActorAssuranceLevel.Strong })
  let actor: ActorMetadata = owner
  const { app, application } = await createCoreRouteTestApp({ sessionActor: { name: 'sessionActor', resolve(c) {
    c.set('actor', actor)
  } } })
  await application.repositories.schools.save(new School({ id: 'paused', name: 'Paused', shortName: 'PAUSED', timeZone: 'UTC', ownerSubjectId: 'owner' }))
  await application.repositories.staffMembers.save(new StaffMember({ id: 'owner-staff', schoolId: 'paused', subjectId: 'owner', firstName: 'A', lastName: 'B' }))
  await application.atomicExecution.execute(() => application.repositories.administration!.put('school', 'paused', { active: false, reason: 'Testing', organizationId: null, automaticInvitations: null, teacherCodes: null, spark: null }, 0, 'paused'))
  const post = (path: string) => app.request(`/core/${path}`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: '{}' })
  for (const selected of [owner, createS2sActorMetadata({ actorId: 'integration', schoolId: 'paused', clientId: 'service', requestId: 'request' })]) {
    actor = selected
    const business = await post('entities/schools/list')
    expect(business.status).toBe(403)
    expect(await business.json()).toMatchObject({ code: 'SCHOOL_SUSPENDED' })
    const capabilities = await post('school-administration/capabilities')
    expect(capabilities.status).toBe(200)
    expect(await capabilities.json()).toMatchObject({ schoolId: 'paused', active: false, sparkEnforcement: 'blocked' })
    expect((await post('school-administration/support/context')).status).toBe(selected === owner ? 200 : 403)
  }
  actor = createStaffActorMetadata({ schoolId: 'paused', staffMemberId: 'other', subjectId: 'other', requestId: 'request', authenticatedAt: new Date() })
  expect((await post('school-administration/support/context')).status).toBe(403)
}, 120000)
