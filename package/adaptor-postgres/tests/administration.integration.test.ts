import { ActorAssuranceLevel, createPlatformActorMetadata, createStaffActorMetadata, provisionEdayaSparkReadS2sClient, reconcileBootstrapPlatformUser } from '@edaya/authorization'
import { ALL_PLATFORM_PERMISSIONS, Guardian, GuardianStudentLink, noOpFileStorage, noOpNotificationGateway, Permission, PlatformUser, School, StaffMember, Student } from '@edaya/core'
import { CommandExecution, grantReviewedOperatorPermissions, initializePlatformSettings, legacyPlatformSettings, registerSchoolWithOwner, resolveGuardianForEdayaSpark, SchoolApplication } from '@edaya/service'
import { PGlite } from '@electric-sql/pglite'
import { expect, test } from 'bun:test'
import { drizzle } from 'drizzle-orm/pglite'
import { PostgresAtomicExecution, PostgresCommandJournal, PostgresDurableWork, PostgresSchoolRepositories, runMigrations } from '../src'

async function fixture(run: (context: {
  db: PGlite
  app: SchoolApplication
  admin: ReturnType<SchoolApplication['administration']>
}) => Promise<void>) {
  const db = new PGlite()
  try {
    const connection = drizzle(db)
    await runMigrations(connection, { driver: 'pglite' })
    const repos = new PostgresSchoolRepositories(connection)
    const atomic = new PostgresAtomicExecution(connection)
    await initializePlatformSettings(repos.administration, atomic, legacyPlatformSettings({}))
    const app = new SchoolApplication({ repositories: repos, atomicExecution: atomic, commandJournal: new PostgresCommandJournal(), durableWork: new PostgresDurableWork(connection), notificationGateway: noOpNotificationGateway, fileStorage: noOpFileStorage })
    await repos.platformUsers.save(new PlatformUser({ id: 'operator', subjectId: 'admin-account', email: 'admin@example.test', isActive: true, permissions: [...ALL_PLATFORM_PERMISSIONS], createdBySubjectId: 'fixture' }))
    const actor = createPlatformActorMetadata({ actorId: 'operator', subjectId: 'admin-account', email: 'admin@example.test', requestId: 'test', authenticatedAt: new Date(), assuranceLevel: ActorAssuranceLevel.Strong })
    await run({ db, app, admin: app.administration(actor) })
  }
  finally {
    await db.close()
  }
}
test('platform receipts stay schoolless; settings revisions, replay, deny precedence and blocked Spark', async () => fixture(async ({ db, app, admin }) => {
  const settings = await admin.settings.read()
  const { revision, initializedAt: _at, ...value } = settings
  const input = { requestId: 'settings-update', revision, reason: 'Pause invitation dispatch', settings: { ...value, accountInvitationsEnabled: false } }
  const concurrent = await Promise.all([admin.settings.update(input), admin.settings.update(input)])
  expect(concurrent.map(result => result.revision)).toEqual([2, 2])
  expect((await admin.settings.update(input)).revision).toBe(2)
  await expect(admin.settings.update({ ...input, requestId: 'stale' })).rejects.toMatchObject({ code: 'ADMIN_REVISION_CONFLICT' })
  await expect(admin.settings.update({ ...input, revision: 2 })).rejects.toMatchObject({ code: 'COMMAND_REPLAY_CONFLICT' })
  await expect(admin.settings.update({ ...input, requestId: 'spark', revision: 2, settings: { ...value, sparkEnabled: false } })).rejects.toMatchObject({ code: 'SPARK_ENFORCEMENT_BLOCKED' })
  expect((await app.administrationPolicy.school('school')).automaticInvitations).toBe(false)
  expect((await db.query('SELECT * FROM command_receipts')).rows).toHaveLength(0)
  expect((await db.query('SELECT * FROM platform_command_receipts')).rows).toHaveLength(1)
  expect((await db.query('SELECT school_id FROM platform_command_audit')).rows).toEqual([{ school_id: null }])
}), 30000)
test('creation email hides tokens, admits an already linked account and consumes once with resumable registration', async () => fixture(async ({ db, app, admin }) => {
  await app.repositories.schools.save(new School({ id: 'existing', name: 'Existing', shortName: 'EXIST', timeZone: 'UTC' }))
  await app.repositories.staffMembers.save(new StaffMember({ id: 'existing-staff', schoolId: 'existing', subjectId: 'recipient', firstName: 'A', lastName: 'B' }))
  const invitation = await admin.invitations.issue({ requestId: 'invite', email: 'owner@example.test', locale: 'en' })
  expect(JSON.stringify(invitation)).not.toContain('token')
  let token = ''
  await app.drainAdministrationMail({ async send(input) {
    token = input.token
  } })
  expect(token.length).toBeGreaterThan(30)
  expect(JSON.stringify((await db.query('SELECT result FROM platform_command_receipts')).rows)).not.toContain(token)
  const admitted = await app.redeemInvitationClaim(invitation.id, 'admit', async () => 'recipient')
  expect(admitted?.creationInvitationId).toBe(invitation.id)
  const session = { user: { id: 'recipient', email: 'owner@example.test', emailVerified: true } }
  const input = { id: 'invited-school', name: 'Invited', shortName: 'INV', timeZone: 'UTC', requestId: 'register', creationInvitationId: invitation.id, edayaSparkS2sKeyMode: 'random' as const }
  const created = await registerSchoolWithOwner(app, session, input)
  expect((await app.administrationPolicy.school(created.school.id)).notifications?.preferred).toBe('email')
  const resumed = await registerSchoolWithOwner(app, session, { ...input, id: 'another-school', requestId: 'resume' })
  expect(created.school.id).toBe('invited-school')
  expect(resumed.school.id).toBe(created.school.id)
  expect(await app.repositories.schools.findById('another-school')).toBeUndefined()
  await expect(registerSchoolWithOwner(app, { user: { ...session.user, id: 'other-account' } }, input)).rejects.toMatchObject({ code: 'CREATION_INVITATION_REQUIRED' })
  expect((await app.repositories.administration!.get('creation-invitation', invitation.id))?.data.status).toBe('consumed')
  await admin.schools.update({ requestId: 'suspend-created', schoolId: created.school.id, revision: 1, active: false, organizationId: null, reason: 'Pause onboarding' })
  await expect(registerSchoolWithOwner(app, session, input)).rejects.toMatchObject({ code: 'SCHOOL_SUSPENDED' })
}), 30000)
test('accepted ownership transfer removes outgoing staff; consented support cannot survive ownership or suspension changes', async () => fixture(async ({ app, admin }) => {
  await app.repositories.schools.save(new School({ id: 'school', name: 'School', shortName: 'SCH', timeZone: 'UTC', ownerSubjectId: 'owner' }))
  await app.repositories.staffMembers.save(new StaffMember({ id: 'owner-staff', schoolId: 'school', subjectId: 'owner', firstName: 'A', lastName: 'B' }))
  const owner = app.administration(createStaffActorMetadata({ staffMemberId: 'owner-staff', schoolId: 'school', subjectId: 'owner', requestId: 'owner', authenticatedAt: new Date(), assuranceLevel: ActorAssuranceLevel.Strong }))
  const support = await owner.support.create({ requestId: 'case', schoolId: 'school', subject: 'Setup help', description: 'Please review the academic structure' })
  const grant = await admin.support.requestGrant({ requestId: 'grant', caseId: support.id, actions: ['school.structure'], minutes: 60 })
  await expect(admin.support.read({ requestId: 'before', grantId: grant.id, action: 'school.structure' })).rejects.toThrow()
  await owner.support.decideGrant({ requestId: 'consent', id: grant.id, revision: grant.revision, decision: 'approve' })
  expect((await admin.support.read({ requestId: 'read', grantId: grant.id, action: 'school.structure' })).structure).toEqual({ academicYears: 0, gradeLevels: 0, classGroups: 0 })
  const history = await admin.operations.audit({ schoolId: 'school' })
  expect(history.map(row => row.action)).toEqual(expect.arrayContaining(['support.case.create', 'support.access.request', 'support.access.decide', 'support.access.read']))
  expect(history.find(row => row.action === 'support.case.create')?.resourceId).toBe(support.id)
  expect(history.find(row => row.action === 'support.access.request')?.resourceId).toBe(grant.id)
  await expect(admin.support.read({ requestId: 'outside', grantId: grant.id, action: 'school.summary' })).rejects.toThrow()
  const transfer = await owner.invitations.transfer('school', { requestId: 'transfer', email: 'recipient@example.test', locale: 'en' })
  await app.redeemInvitationClaim(transfer.id, 'accept', async () => 'recipient')
  expect((await app.repositories.schools.findById('school'))?.ownerSubjectId).toBe('recipient')
  expect((await app.repositories.staffMembers.findById('owner-staff'))?.isActive).toBe(false)
  await expect(admin.support.read({ requestId: 'after', grantId: grant.id, action: 'school.structure' })).rejects.toThrow()
  await admin.schools.update({ requestId: 'suspend', schoolId: 'school', revision: 0, active: false, organizationId: null, reason: 'Operational hold' })
  await expect(app.administrationPolicy.assertActive('school')).rejects.toMatchObject({ code: 'SCHOOL_SUSPENDED' })
}), 30000)
test('integration keys have explicit scopes, revision checks and one-time secret display', async () => fixture(async ({ db, app, admin }) => {
  await app.repositories.schools.save(new School({ id: 'school', name: 'School', shortName: 'SCH', timeZone: 'UTC' }))
  const input = { requestId: 'key', schoolId: 'school', clientId: 'service', accessClass: 'read', actionScopes: [Permission.SCHOOL_STRUCTURE_READ], expiresAt: null }
  const result = await admin.integrations.create(input)
  expect(result.actionScopes).toEqual([Permission.SCHOOL_STRUCTURE_READ])
  expect(JSON.stringify((await db.query('SELECT result FROM platform_command_receipts')).rows)).not.toContain(result.apiKey)
  await expect(admin.integrations.create(input)).rejects.toMatchObject({ code: 'SECRET_ALREADY_DISPLAYED' })
  await expect(admin.integrations.update({ requestId: 'invalid', id: result.id, revision: result.revision, accessClass: 'read', actionScopes: [Permission.PLATFORM_USER_MANAGE], expiresAt: null, reason: 'Invalid scope' })).rejects.toThrow()
  const revoked = await admin.integrations.revoke({ requestId: 'revoke', id: result.id, revision: result.revision, reason: 'Retired integration' })
  expect(revoked.isActive).toBe(false)
  expect((await admin.operations.audit({ schoolId: 'school' })).map(row => row.action)).toContain('platform.integration.revoke')
  await expect(admin.integrations.rotate({ requestId: 'rotate', id: result.id, revision: revoked.revision, reason: 'Attempt rotation' })).rejects.toMatchObject({ code: 'S2S_CLIENT_INACTIVE' })
}), 30000)
test('mail policy pauses attempts; resend rotates links and uncertain delivery is not repeated', async () => fixture(async ({ db, app, admin }) => {
  const invitation = await admin.invitations.issue({ requestId: 'mail', email: 'mail@example.test' })
  const before = await app.repositories.administration!.get('creation-invitation', invitation.id)
  const { revision, initializedAt: _at, ...settings } = await admin.settings.read()
  await admin.settings.update({ requestId: 'pause', revision, settings: { ...settings, accountInvitationsEnabled: false }, reason: 'Pause dispatch' })
  let calls = 0
  await app.drainAdministrationMail({ async send() {
    calls++
  } })
  expect(calls).toBe(0)
  expect((await db.query('SELECT attempts FROM platform_command_outbox')).rows).toEqual([{ attempts: 0 }])
  await admin.settings.update({ requestId: 'resume', revision: revision + 1, settings, reason: 'Resume dispatch' })
  await db.query('UPDATE platform_command_outbox SET available_at=now()')
  await app.drainAdministrationMail({ async send() {
    calls++
    throw new Error('Sensitive provider response')
  } })
  await app.drainAdministrationMail({ async send() {
    calls++
  } })
  expect(calls).toBe(1)
  const uncertain = (await admin.invitations.list({}))[0]!
  expect(uncertain.delivery).toBe('uncertain')
  await admin.invitations.act({ requestId: 'resend', id: uncertain.id, revision: uncertain.revision, action: 'resend' })
  const after = await app.repositories.administration!.get('creation-invitation', invitation.id)
  expect(after?.data.tokenHash).not.toBe(before?.data.tokenHash)
  expect(after?.data.deliveryVersion).toBe(2)
  await app.drainAdministrationMail({ async send() {
    calls++
    return 'failed' as const
  } })
  expect(calls).toBe(2)
  expect((await admin.invitations.list({}))[0]?.delivery).toBe('failed')
  expect(JSON.stringify((await db.query('SELECT * FROM platform_command_audit')).rows)).not.toContain('Sensitive provider response')
}), 30000)
test('settings seed only once; organization archive rejects membership; search stays bounded', async () => fixture(async ({ app, admin }) => {
  await initializePlatformSettings(app.repositories.administration!, app.atomicExecution, () => {
    throw new Error('Must not reread legacy configuration')
  })
  expect(() => legacyPlatformSettings({ profilePhotoMaxBytes: 1 })).toThrow()
  const organization = { name: 'Regional schools', email: null, phone: null, address: null, archived: false }
  const group = await admin.schools.saveOrganization({ requestId: 'group', id: 'group', revision: 0, organization })
  await app.repositories.schools.save(new School({ id: 'school', name: 'School', shortName: 'SCH', timeZone: 'UTC' }))
  await admin.schools.update({ requestId: 'join', schoolId: 'school', revision: 0, active: true, organizationId: group.id, reason: 'Assign organization' })
  expect((await admin.schools.list({ organizationId: group.id })).items.map(s => s.id)).toEqual(['school'])
  expect((await admin.schools.list({ organizationId: null })).total).toBe(0)
  await expect(admin.schools.saveOrganization({ requestId: 'archive', id: group.id, revision: group.revision, organization: { ...organization, archived: true } })).rejects.toMatchObject({ code: 'ORGANIZATION_NOT_EMPTY' })
  expect((await admin.schools.organizations({ search: 'Regional' })).items).toHaveLength(1)
  expect((await admin.schools.organizations({ search: 'unrelated' })).items).toHaveLength(0)
  await admin.schools.update({ requestId: 'leave', schoolId: 'school', revision: 1, active: true, organizationId: null, reason: 'Remove organization' })
  expect((await admin.schools.saveOrganization({ requestId: 'archive-empty', id: group.id, revision: group.revision, organization: { ...organization, archived: true } })).archived).toBe(true)
}), 30000)
test('inactive recipients cannot take ownership; acceptance is concurrent-safe; support notes stay internal', async () => fixture(async ({ app, admin }) => {
  await app.repositories.schools.save(new School({ id: 'school', name: 'School', shortName: 'SCH', timeZone: 'UTC', ownerSubjectId: 'owner' }))
  await app.repositories.staffMembers.save(new StaffMember({ id: 'owner-staff', schoolId: 'school', subjectId: 'owner', firstName: 'A', lastName: 'B' }))
  await app.repositories.staffMembers.save(new StaffMember({ id: 'inactive-staff', schoolId: 'school', subjectId: 'inactive', firstName: 'C', lastName: 'D', isActive: false }))
  const owner = app.administration(createStaffActorMetadata({ staffMemberId: 'owner-staff', schoolId: 'school', subjectId: 'owner', requestId: 'owner', authenticatedAt: new Date(), assuranceLevel: ActorAssuranceLevel.Strong }))
  const support = await owner.support.create({ requestId: 'case', schoolId: 'school', subject: 'Account setup', description: 'Please help configure our school' })
  await admin.support.reply({ requestId: 'note', id: support.id, revision: support.revision, text: 'Internal diagnosis', internal: true })
  expect((await owner.support.list({}, 'school'))[0]?.replies).toEqual([])
  await expect(owner.support.list({}, 'another-school')).rejects.toThrow()
  const invalid = await owner.invitations.transfer('school', { requestId: 'invalid', email: 'inactive@example.test' })
  await expect(app.redeemInvitationClaim(invalid.id, 'accept-inactive', async () => 'inactive')).rejects.toMatchObject({ code: 'TRANSFER_MEMBERSHIP_INACTIVE' })
  expect((await app.repositories.schools.findById('school'))?.ownerSubjectId).toBe('owner')
  const invitation = await owner.invitations.transfer('school', { requestId: 'valid', email: 'new@example.test', retainOutgoingStaff: true })
  const results = await Promise.all([app.redeemInvitationClaim(invitation.id, 'accept-one', async () => 'new'), app.redeemInvitationClaim(invitation.id, 'accept-two', async () => 'new')])
  expect(results.map(result => result?.schoolId)).toEqual(['school', 'school'])
  expect(await app.repositories.staffMembers.count({ schoolId: 'school', subjectId: 'new' })).toBe(1)
  expect((await app.repositories.staffMembers.findById('owner-staff'))?.isActive).toBe(true)
  expect((await app.repositories.administration!.get('ownership-transfer', invalid.id))?.data.status).toBe('revoked')
  await admin.schools.update({ requestId: 'suspend', schoolId: 'school', revision: 0, active: false, organizationId: null, reason: 'Access review' })
  await expect(owner.support.list({}, 'school')).rejects.toMatchObject({ code: 'SCHOOL_SUSPENDED' })
}), 30000)

test('reviewed grants and bootstrap upgrades are idempotent; inactive operators remain blocked', async () => fixture(async ({ app, admin }) => {
  const repos = app.repositories
  const target = new PlatformUser({ id: 'reviewed', subjectId: 'reviewed-account', email: 'reviewed@example.test', isActive: true, permissions: [Permission.PLATFORM_USER_READ], createdBySubjectId: 'fixture' })
  await repos.platformUsers.save(target)
  const bootstrap = { subjectId: target.subjectId, email: target.email, emailVerified: true }
  const commands = new CommandExecution(app.atomicExecution, new PostgresCommandJournal())
  const grant = { requestId: 'reviewed-migration', operatorIds: [target.id], permissions: [Permission.PLATFORM_SETTINGS_READ], reason: 'Reviewed rollout access' }
  expect(await grantReviewedOperatorPermissions(repos.platformUsers, commands, grant)).toEqual({ changed: [target.id] })
  expect(await grantReviewedOperatorPermissions(repos.platformUsers, commands, grant)).toEqual({ changed: [target.id] })
  expect((await repos.platformUsers.findById(target.id))?.revision).toBe(target.revision + 1)
  const reconciled = await Promise.all(Array.from({ length: 3 }, () => reconcileBootstrapPlatformUser(repos.platformUsers, bootstrap, app.atomicExecution)))
  expect(reconciled.map(user => user?.revision)).toEqual([3, 3, 3])
  expect(reconciled[0]?.permissions).toEqual([...ALL_PLATFORM_PERMISSIONS])
  await expect(admin.operators.update({ requestId: 'self', id: 'operator', revision: 1, active: false, permissions: [Permission.PLATFORM_USER_MANAGE], reason: 'Self edit attempt' })).rejects.toMatchObject({ code: 'PLATFORM_USER_SELF_EDIT' })
  const disabled = await admin.operators.update({ requestId: 'disable', id: target.id, revision: 3, active: false, permissions: [Permission.PLATFORM_USER_READ], reason: 'Disable test operator' })
  expect(disabled.isActive).toBe(false)
  expect(await reconcileBootstrapPlatformUser(repos.platformUsers, bootstrap, app.atomicExecution)).toBeUndefined()
  expect((await repos.platformUsers.findById(target.id))?.isActive).toBe(false)
  await expect(grantReviewedOperatorPermissions(repos.platformUsers, commands, { ...grant, requestId: 'disabled-grant' })).rejects.toMatchObject({ code: 'PLATFORM_USER_UNAVAILABLE' })
}), 30000)

test('suspension leaves business work pending without attempts and permits security cleanup', async () => fixture(async ({ app, admin, db }) => {
  await app.repositories.schools.save(new School({ id: 'paused', name: 'Paused', shortName: 'PAUSE', timeZone: 'UTC' }))
  await admin.schools.update({ requestId: 'pause-work', schoolId: 'paused', revision: 0, active: false, organizationId: null, reason: 'Pause queued work' })
  await db.query('INSERT INTO command_receipts (id, school_id, command, caller_id, request_id, request_digest, result_mode, status) VALUES (\'work-receipt\',\'paused\',\'test.work\',\'fixture\',\'fixture-work\',\'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\',\'ordinary\',\'claimed\')')
  await db.query('INSERT INTO command_outbox (id,receipt_id,school_id,kind,version,resource_type,resource_id) VALUES (\'business\',\'work-receipt\',\'paused\',\'document.render\',1,\'document\',\'one\'), (\'security\',\'work-receipt\',\'paused\',\'private-file.cleanup\',1,\'attachment\',\'two\')')
  const work = new PostgresDurableWork(drizzle(db))
  const eligible = await work.claim({ kinds: ['document.render', 'private-file.cleanup'], limit: 10, leaseMs: 10000 })
  expect(eligible.map(row => row.id)).toEqual(['security'])
  expect((await db.query('SELECT attempts,status FROM command_outbox WHERE id=\'business\'')).rows).toEqual([{ attempts: 0, status: 'pending' }])
  await admin.schools.update({ requestId: 'resume-work', schoolId: 'paused', revision: 1, active: true, organizationId: null, reason: 'Resume queued work' })
  expect((await work.claim({ kinds: ['document.render'], limit: 10, leaseMs: 10000 })).map(row => row.id)).toEqual(['business'])
  await db.query(`UPDATE command_outbox SET status='failed',failure_code='TRANSIENT',lease_id=NULL,lease_expires_at=NULL WHERE id='business'`)
  const filter = { schoolId: 'paused', retryable: true, kind: 'document.render', failureCode: 'TRANSIENT', status: 'failed' }
  expect(await admin.operations.diagnostics(filter)).toHaveLength(1)
  expect((await admin.operations.attention()).jobs).toBe(1)
  expect(await admin.operations.diagnostics({ ...filter, to: '2000-01-01T00:00:00Z' })).toHaveLength(0)
  expect(await admin.operations.diagnostics({ ...filter, retryable: false })).toHaveLength(0)
}), 30000)

test('managed Spark credentials remain unchanged until the vault handoff can be qualified', async () => fixture(async ({ app, admin }) => {
  await app.repositories.schools.save(new School({ id: 'school', name: 'School', shortName: 'SCH', timeZone: 'UTC' }))
  const { client } = await provisionEdayaSparkReadS2sClient(app.repositories.s2sClients, { schoolId: 'school', createdBySubjectId: 'owner', keyMode: 'random' })
  const input = { schoolId: 'school', clientId: 'edaya-spark', accessClass: 'read', actionScopes: [Permission.SCHOOL_STRUCTURE_READ], expiresAt: null }
  const action = { id: client.id, revision: client.revision, reason: 'Managed key change' }
  await expect(admin.integrations.create({ ...input, requestId: 'manual-spark' })).rejects.toMatchObject({ code: 'SPARK_CREDENTIAL_HANDOFF_BLOCKED' })
  await expect(admin.integrations.rotate({ ...action, requestId: 'rotate-spark' })).rejects.toMatchObject({ code: 'SPARK_CREDENTIAL_HANDOFF_BLOCKED' })
  await expect(admin.integrations.revoke({ ...action, requestId: 'revoke-spark' })).rejects.toMatchObject({ code: 'SPARK_CREDENTIAL_HANDOFF_BLOCKED' })
  await expect(admin.integrations.update({ ...action, requestId: 'update-spark', accessClass: 'read', actionScopes: input.actionScopes, expiresAt: null })).rejects.toMatchObject({ code: 'SPARK_CREDENTIAL_HANDOFF_BLOCKED' })
  expect((await app.repositories.s2sClients.findById(client.id))?.data).toEqual(client.data)
  expect((await admin.integrations.list({})).items[0]?.sparkManaged).toBe(true)
}), 30000)

test('the internal Spark lookup excludes suspended school data and fails closed if policy is unavailable', async () => fixture(async ({ app, admin, db }) => {
  for (const id of ['active', 'paused']) {
    await app.repositories.schools.save(new School({ id, name: id, shortName: id, timeZone: 'UTC' }))
    await app.repositories.guardians.save(new Guardian({ id: `guardian-${id}`, schoolId: id, subjectId: 'guardian-account', firstName: id, lastName: 'Guardian' }))
    await app.repositories.students.save(new Student({ id: `student-${id}`, schoolId: id, firstName: id, lastName: 'Student' }))
    await app.repositories.guardianLinks.save(new GuardianStudentLink({ id: `link-${id}`, schoolId: id, guardianId: `guardian-${id}`, studentId: `student-${id}` }))
  }
  await admin.schools.update({ requestId: 'pause-lookup', schoolId: 'paused', revision: 0, active: false, organizationId: null, reason: 'Pause school access' })
  const result = await resolveGuardianForEdayaSpark(app.repositories, 'guardian-account')
  expect(result.schools.map(row => row.schoolId)).toEqual(['active'])
  expect(result.children.map(row => row.studentId)).toEqual(['student-active'])
  expect(JSON.stringify(result)).not.toContain('paused')
  await admin.schools.update({ requestId: 'pause-all-lookup', schoolId: 'active', revision: 0, active: false, organizationId: null, reason: 'Pause all access' })
  expect(await resolveGuardianForEdayaSpark(app.repositories, 'guardian-account')).toEqual({ schoolId: '', displayName: '', children: [], schools: [] })
  await db.query('DELETE FROM administration_records WHERE kind=\'settings\'')
  await expect(resolveGuardianForEdayaSpark(app.repositories, 'guardian-account')).rejects.toMatchObject({ code: 'ADMIN_SETTINGS_UNAVAILABLE' })
}), 30000)

test('school lookup is minimal, permission gated and stable across duplicate names', async () => fixture(async ({ app, admin }) => {
  for (const id of ['a', 'b'])
    await app.repositories.schools.save(new School({ id, name: 'Twin', shortName: 'XX', city: id, timeZone: 'UTC' }))
  await admin.schools.update({ requestId: 'hold', schoolId: 'a', revision: 0, active: false, organizationId: null, reason: 'Review' })
  expect((await admin.operations.attention()).schools).toBe((await admin.schools.list({ active: false })).total)
  const caller = await app.repositories.platformUsers.findById('operator')
  await app.repositories.platformUsers.save(new PlatformUser({ ...caller!.data, permissions: [Permission.S2S_CLIENT_READ] }))
  const result = await admin.schools.lookup({ search: 'xx', limit: 1, offset: 1 })
  expect(result.total).toBe(2)
  expect(result.items).toEqual([{ id: 'b', name: 'Twin', shortName: 'XX', city: 'b', country: null }])
  await expect(admin.schools.list({})).rejects.toThrow()
  await expect(admin.operations.attention()).rejects.toThrow()
  await app.repositories.platformUsers.save(new PlatformUser({ ...caller!.data, permissions: [Permission.PLATFORM_SETTINGS_READ] }))
  await expect(admin.schools.lookup({})).rejects.toThrow()
}), 30000)

test('legacy writes preserve notification choices, including a locked preferred channel', async () => fixture(async ({ app, admin }) => {
  await app.repositories.schools.save(new School({ id: 's', name: 'School', shortName: 'SCH', timeZone: 'UTC', ownerSubjectId: 'owner' }))
  await app.repositories.staffMembers.save(new StaffMember({ id: 'o', schoolId: 's', subjectId: 'owner', firstName: 'A', lastName: 'B' }))
  const owner = app.administration(createStaffActorMetadata({ staffMemberId: 'o', schoolId: 's', subjectId: 'owner', requestId: 'owner', authenticatedAt: new Date(), assuranceLevel: ActorAssuranceLevel.Strong }))
  const preferences = { automaticInvitations: null, teacherCodes: null }
  expect((await owner.settings.preferences('s')).effective.notifications).toBeNull()
  const notifications = { enabled: ['email', 'push'] as ('email' | 'push')[], preferred: 'email' as const }
  await owner.settings.updatePreferences('s', { requestId: 'choose', revision: 0, preferences: { ...preferences, notifications } })
  const settings = legacyPlatformSettings({})
  await admin.settings.update({ requestId: 'lock', revision: 1, reason: 'Provider outage', settings: { ...settings, notifyEmail: false } })
  await admin.settings.update({ requestId: 'legacy', revision: 2, reason: 'Adjust limits', settings })
  const result = await owner.settings.updatePreferences('s', { requestId: 'old-client', revision: 1, preferences })
  expect(result.preferences.notifications).toEqual(notifications)
  expect(result.effective.notifications).toEqual({ enabled: ['push'], preferred: null })
  await expect(owner.settings.updatePreferences('s', { requestId: 'clear-locked', revision: 2, preferences: { ...preferences, notifications: { enabled: [], preferred: null } } })).rejects.toThrow()
  await admin.settings.update({ requestId: 'restore', revision: 3, reason: 'Provider back', settings: { ...settings, notifyEmail: true } })
  expect((await owner.settings.preferences('s')).effective.notifications).toEqual(notifications)
}), 30000)
