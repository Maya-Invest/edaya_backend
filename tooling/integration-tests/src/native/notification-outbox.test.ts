import type { PostgresTransactionalDb } from '@edaya/adaptor-postgres'
import { createNotifyInvitationDeliveryPort, createNotifyNotificationGateway, createNotifyRuntimeFromDrizzle, drainPendingSchoolNotifications, recordSchoolPhoneReceipt } from '@edaya/adaptor-notify'
import { PostgresAtomicExecution, runMigrations, transactionContext } from '@edaya/adaptor-postgres'
import { createSystemActorMetadata } from '@edaya/authorization'
import { AccountInvitation, AccountInvitationContactChannel, AccountInvitationKind, AccountInvitationStatus, MessageDeliveryRecipientKind, noOpFileStorage, noOpNotificationGateway, School, StaffMember, withShortName } from '@edaya/core'
import { resolveInvitationDispatchRecipient, SchoolApplication } from '@edaya/service'
import { afterAll, beforeAll, expect, test } from 'bun:test'
import { createPostgresSchoolDatabase } from '@/runtime/shared/school-database'
import { PostgresCommandJournal } from '../../../../package/adaptor-postgres/src/stores/command-journal-store'
import { createFixtureRepositories } from '../utils/fixture-repositories'

const url = process.env.EDAYA_NATIVE_TEST_URL
if (!url || new URL(url).hostname !== '127.0.0.1')
  throw new Error('Use the disposable native test runner')
const handles = await Promise.all([createPostgresSchoolDatabase(url), createPostgresSchoolDatabase(url)])
let emails = 0
let pushes = 0
let failPush = true
const runtimes = handles.map(handle => createNotifyRuntimeFromDrizzle({
  db: handle.db,
  getExecutor: () => transactionContext.getStore() ?? handle.db,
  env: { EMAIL_TRANSPORT: 'log' },
  email: { send: async () => {
    emails++
    return { providerMessageId: 'synthetic-email' }
  } },
  sms: { implemented: false, send: async () => ({ status: 'rejected' as const, reason: 'SMS_UNIMPLEMENTED', retryable: false }) },
  fcm: { send: async () => {
    pushes++
    if (failPush)
      throw new Error('Synthetic push failure')
    return {}
  } },
}))
const runtime = runtimes[0]!
const gateway = createNotifyNotificationGateway({ runtime })
const recipient = { kind: MessageDeliveryRecipientKind.Guardian, id: 'outbox-guardian', subjectId: 'outbox-subject' }
const intent = (id: string) => ({ idempotencyKey: id, schoolId: 'outbox-school', kind: 'event' as const, eventKey: 'test', title: 'Synthetic', body: 'Fixture only', recipients: [recipient] })
beforeAll(async () => {
  await runMigrations(handles[0]!.db, { driver: 'node-postgres' })
  for (const runtime of runtimes) runtime.resolveSchoolRecipient = async () => ({ schoolId: 'outbox-school', recipient, email: 'fixture@example.test', preferences: { channels: { email: true, push: true } } })
  await gateway.registerPushDevice!({ schoolId: 'outbox-school', subjectId: recipient.subjectId, appId: 'guardian', installationId: 'native-installation', profileKind: 'guardian', profileId: recipient.id, provider: 'fcm', token: 'synthetic-device' })
})
afterAll(async () => {
  await Promise.all(handles.map(handle => handle.dispose()))
})

test('pool-size-one enqueue joins the transaction and rolls back without sending', async () => {
  const atomic = new PostgresAtomicExecution(handles[0]!.db as PostgresTransactionalDb)
  await expect(atomic.execute(async () => {
    await gateway.enqueue(intent('outbox-rollback'))
    throw new Error('Rollback fixture')
  })).rejects.toThrow('Rollback fixture')
  expect(await runtime.sql.query('SELECT idempotency_key FROM notify.jobs WHERE delivery_id = $1 AND tenant = \'outbox-school\'', ['outbox-rollback'])).toHaveLength(0)
  expect(emails).toBe(0)
}, 10000)

test('two dispatchers claim once and retry only the failed channel', async () => {
  await gateway.enqueue(intent('outbox-partial'))
  expect(emails).toBe(0)
  await Promise.all(runtimes.map(item => drainPendingSchoolNotifications(item)))
  expect(emails).toBe(1)
  expect(pushes).toBe(1)
  const [job] = await runtime.sql.query<{ status: string }>('SELECT status FROM notify.jobs WHERE delivery_id = $1 AND tenant = \'outbox-school\'', ['outbox-partial'])
  expect(job?.status).toBe('failed')
  failPush = false
  await runtime.sql.execute('UPDATE notify.jobs SET next_attempt_at = NULL WHERE delivery_id = $1 AND tenant = \'outbox-school\'', ['outbox-partial'])
  await drainPendingSchoolNotifications(runtime)
  expect(emails).toBe(1)
  expect(pushes).toBe(2)
  await drainPendingSchoolNotifications(runtime)
  expect(pushes).toBe(2)
})

test('an expired dispatch lease is recovered by another instance', async () => {
  await gateway.enqueue(intent('outbox-recover'))
  await runtime.sql.execute('UPDATE notify.jobs SET status = \'sending\', lease_id = \'dead-worker\', lease_expires_at = NOW() - INTERVAL \'1 minute\' WHERE delivery_id = $1 AND tenant = \'outbox-school\'', ['outbox-recover'])
  await drainPendingSchoolNotifications(runtimes[1]!)
  const [job] = await runtime.sql.query<{ status: string }>('SELECT status FROM notify.jobs WHERE delivery_id = $1 AND tenant = \'outbox-school\'', ['outbox-recover'])
  expect(job?.status).toBe('sent')
})

test('independent workers preserve identical delivery IDs and device registrations in two schools', async () => {
  for (const item of runtimes)
    item.resolveSchoolRecipient = async request => ({ schoolId: request.schoolId, recipient, email: 'fixture@example.test', preferences: { channels: { email: true, push: true } } })
  const beforeEmails = emails
  const beforePushes = pushes
  await gateway.registerPushDevice!({ schoolId: 'other-outbox-school', subjectId: recipient.subjectId, appId: 'guardian', installationId: 'native-installation', profileKind: 'guardian', profileId: recipient.id, provider: 'fcm', token: 'other-synthetic-device' })
  await gateway.enqueue(intent('shared-logical-delivery'))
  await createNotifyNotificationGateway({ runtime: runtimes[1]! }).enqueue({ ...intent('shared-logical-delivery'), schoolId: 'other-outbox-school' })
  await gateway.unregisterPushDevice!({ schoolId: 'outbox-school', subjectId: recipient.subjectId, appId: 'guardian', installationId: 'native-installation', provider: 'fcm' })
  await Promise.all(runtimes.map(item => drainPendingSchoolNotifications(item)))
  expect(emails - beforeEmails).toBe(2)
  expect(pushes - beforePushes).toBe(1)
  expect(await runtime.sql.query('SELECT tenant, status FROM notify.jobs WHERE delivery_id = $1 ORDER BY tenant', ['shared-logical-delivery'])).toEqual([
    { tenant: 'other-outbox-school', status: 'sent' },
    { tenant: 'outbox-school', status: 'sent' },
  ])
})

test('invitation intent rolls back with business state and dispatches only after commit with current expiry', async () => {
  const repositories = handles.map(handle => createFixtureRepositories(handle.db))
  const atomic = new PostgresAtomicExecution(handles[0]!.db as PostgresTransactionalDb)
  const apps = handles.map((handle, index) => new SchoolApplication({ commandJournal: new PostgresCommandJournal(), repositories: repositories[index]!, atomicExecution: new PostgresAtomicExecution(handle.db as PostgresTransactionalDb), fileStorage: noOpFileStorage, notificationGateway: noOpNotificationGateway }))
  let sends = 0
  for (const [index, item] of runtimes.entries()) {
    item.resolveInvitationRecipient = request => resolveInvitationDispatchRecipient(apps[index]!.forActor(createSystemActorMetadata({
      schoolId: request.schoolId,
      systemId: 'invitation-dispatch',
      requestId: 'dispatch-test',
      reason: 'Native fixture',
    })).baseService, request)
    item.email = { send: async () => {
      expect(transactionContext.getStore()).toBeUndefined()
      await item.sql.query('SELECT 1')
      sends++
      return { providerMessageId: 'native-invitation' }
    } }
    item.openInvitationToken = () => 'native-invitation-token-1234567890'
    item.webappOrigin = 'https://app.edayaplus.com'
    item.adapters = { businessPhone: {}, invitationPhone: {}, invitationEmail: { async sendInvitationEmail(message) {
      expect(message.invitationToken).toBe('native-invitation-token-1234567890')
      expect(message.inviteUrl).toBe('https://app.edayaplus.com/invite/staff/native-invitation-token-1234567890')
      const result = await item.email.send({ from: item.from, to: message.destination, subject: message.subject, html: message.body, idempotencyKey: message.attemptId })
      return { status: 'accepted', providerMessageId: result.providerMessageId }
    } } }
  }
  const repo = repositories[0]!
  await repo.schools.save(new School(withShortName({ id: 'invitation-school', name: 'Invitations', timeZone: 'UTC' })))
  await repo.staffMembers.save(new StaffMember({ id: 'invitation-creator', schoolId: 'invitation-school', firstName: 'Fixture', lastName: 'Staff' }))
  const port = createNotifyInvitationDeliveryPort(runtime)
  const enqueue = async (id: string) => {
    await repo.staffMembers.save(new StaffMember({ id, schoolId: 'invitation-school', firstName: 'Fixture', lastName: id, email: 'synthetic@example.test' }))
    const invitation = new AccountInvitation({ id, schoolId: 'invitation-school', kind: AccountInvitationKind.Staff, targetId: id, createdByStaffId: 'invitation-creator', contactChannel: AccountInvitationContactChannel.Email, contactValue: 'synthetic@example.test', tokenHash: `hash-${id}`, expiresAt: new Date(Date.now() + 60000) })
    await repo.accountInvitations.save(invitation)
    await port.deliver({ invitationId: id, schoolId: invitation.schoolId, contactChannel: invitation.contactChannel, contactValue: invitation.contactValue, displayName: 'Synthetic', actorKind: AccountInvitationKind.Staff, encryptedToken: 'fixture-envelope', expiresAt: invitation.expiresAt, emailSubject: 'Fixture', emailBody: 'Synthetic' })
    expect(sends).toBe(0)
    return invitation
  }
  await expect(atomic.execute(async () => {
    await enqueue('invitation-rollback')
    throw new Error('Rollback invitation')
  })).rejects.toThrow('Rollback invitation')
  expect(await repo.accountInvitations.findById('invitation-rollback')).toBeUndefined()
  expect(await runtime.sql.query('SELECT idempotency_key FROM notify.jobs WHERE delivery_id = \'invitation-rollback\'')).toHaveLength(0)
  await atomic.execute(() => enqueue('invitation-committed'))
  const expired = await atomic.execute(() => enqueue('invitation-expired'))
  await repo.accountInvitations.save(expired.copyWith({ expiresAt: new Date(0), status: AccountInvitationStatus.Pending }))
  await Promise.all(runtimes.map(item => drainPendingSchoolNotifications(item)))
  expect(sends).toBe(1)
  expect(await runtime.sql.query('SELECT delivery_id, status FROM notify.jobs WHERE tenant = \'invitation-school\' ORDER BY delivery_id')).toEqual([
    { delivery_id: 'invitation-committed', status: 'sent' },
    { delivery_id: 'invitation-expired', status: 'cancelled' },
  ])
}, 10000)

test('business delivery pins one method and one attempt per installation and replays no submissions', async () => {
  const profile = { kind: MessageDeliveryRecipientKind.Guardian, id: 'typed-profile', subjectId: 'typed-account' }
  const called: string[] = []
  let active = true
  const typed = createNotifyRuntimeFromDrizzle({
    db: handles[0]!.db,
    env: {},
    email: runtime.email,
    sms: runtime.sms,
    fcm: runtime.fcm,
    adapters: {
      invitationPhone: {},
      businessEmail: { async sendBusinessEmail(input) {
        called.push(input.destination)
        return { status: 'accepted' }
      } },
      businessPush: { async sendBusinessPush(input) {
        called.push(input.destination)
        return { status: 'accepted' }
      } },
      businessPhone: { whatsapp: { supports: () => true, async sendBusinessPhone(input) {
        expect(input.variables).toEqual({ studentName: 'Fixture' })
        called.push(input.destination)
        const receipt = { attemptId: input.attemptId, messageId: 'wa-business', destination: input.destination, timestamp: Date.now() }
        for (const status of ['read', 'delivered', 'read'] as const)
          await recordSchoolPhoneReceipt(runtime.sql, { ...receipt, id: `receipt-${status}`, status })
        return { status: 'accepted', providerMessageId: receipt.messageId }
      } } },
    },
    resolveSchoolRecipient: async () => active
      ? { schoolId: 'typed-school', recipient: profile, email: 'school@example.test', phone: '+2250700000002', phoneMethod: 'whatsapp', locale: 'en', preferences: { channels: { email: true, sms: true, push: true } } }
      : undefined,
  })
  const port = createNotifyNotificationGateway({ runtime: typed })
  const event = { ...intent('typed-attempts'), schoolId: 'typed-school', eventKey: 'attendance.recorded', variables: { studentName: 'Fixture' }, recipients: [profile], enableSms: true }
  for (const installationId of ['device-a', 'device-b'])
    await port.registerPushDevice!({ schoolId: event.schoolId, subjectId: profile.subjectId, appId: 'guardian', installationId, profileKind: 'guardian', profileId: profile.id, provider: 'fcm', token: installationId })
  await port.enqueue(event)
  await Promise.all([drainPendingSchoolNotifications(typed), drainPendingSchoolNotifications(typed)])
  await port.enqueue(event)
  await drainPendingSchoolNotifications(typed)
  expect(called.sort()).toEqual(['+2250700000002', 'device-a', 'device-b', 'school@example.test'])
  expect(await runtime.sql.query('SELECT method,status,transport_status FROM notify.delivery_attempts WHERE subject_id=\'typed-account\' ORDER BY method')).toEqual([
    { method: 'email', status: 'sent', transport_status: null },
    { method: 'push', status: 'sent', transport_status: null },
    { method: 'push', status: 'sent', transport_status: null },
    { method: 'whatsapp', status: 'sent', transport_status: 'read' },
  ])
  active = false
  await port.enqueue({ ...event, idempotencyKey: 'typed-revoked' })
  await drainPendingSchoolNotifications(typed)
  expect(called).toHaveLength(4)
  expect(await runtime.sql.query('SELECT DISTINCT failure_reason FROM notify.job_recipients WHERE subject_id=\'typed-account\' AND status=\'cancelled\'')).toEqual([{ failure_reason: 'access_revoked' }])
})

test('invitation receipts preserve submission status and a disabled method stays skipped after re-enable', async () => {
  const destination = '+2250700000042'
  const schoolId = 'receipt-school'
  const submissions: string[] = []
  const adapter: import('@edaya/core').InvitationPhonePort = {
    supports: phone => phone === destination,
    async sendInvitationPhone(message) {
      submissions.push(message.attemptId)
      const receipt = { attemptId: message.attemptId, messageId: 'wa-invitation', destination, timestamp: Date.now() }
      for (const status of ['delivered', 'read', 'sent', 'read'] as const)
        await recordSchoolPhoneReceipt(runtime.sql, { ...receipt, id: `invitation-receipt-${status}`, status })
      return { status: 'accepted', providerMessageId: receipt.messageId }
    },
  }
  const adapters: import('@edaya/core').SchoolDeliveryAdapters = { invitationPhone: { whatsapp: adapter }, businessPhone: {} }
  const typed = createNotifyRuntimeFromDrizzle({
    db: handles[0]!.db,
    env: {},
    email: runtime.email,
    sms: runtime.sms,
    fcm: runtime.fcm,
    adapters,
    openInvitationToken: () => 'wa-invitation-token-1234567890',
    webappOrigin: 'https://app.edayaplus.com',
    resolveInvitationRecipient: async ({ invitationId }) => ({ schoolId, invitationId, contactChannel: 'phone', contactValue: destination }),
  })
  const port = createNotifyInvitationDeliveryPort(typed)
  const send = (invitationId: string) => port.deliver({ invitationId, schoolId, contactChannel: 'phone', contactValue: destination, phoneMethod: 'whatsapp', schoolName: 'Fixture', displayName: 'Recipient', actorKind: AccountInvitationKind.Guardian, encryptedToken: 'fixture-envelope', expiresAt: new Date(Date.now() + 60000) })
  await send('invitation-receipts')
  await drainPendingSchoolNotifications(typed)
  expect(await runtime.sql.query('SELECT purpose, method, status, transport_status FROM notify.delivery_attempts WHERE attempt_id=$1', [submissions[0]])).toEqual([
    { purpose: 'invitation', method: 'whatsapp', status: 'sent', transport_status: 'read' },
  ])
  await send('invitation-disabled')
  delete adapters.invitationPhone.whatsapp
  await drainPendingSchoolNotifications(typed)
  adapters.invitationPhone.whatsapp = adapter
  await drainPendingSchoolNotifications(typed)
  expect(submissions).toHaveLength(1)
  expect(await runtime.sql.query(`SELECT r.status,r.failure_reason FROM notify.jobs j JOIN notify.job_recipients r USING (idempotency_key)
    WHERE j.tenant=$1 AND j.delivery_id='invitation-disabled' AND r.channel='sms'`, [schoolId])).toEqual([{ status: 'cancelled', failure_reason: 'method_unavailable' }])
})

test('a temporary push rejection retries only the affected installation', async () => {
  const schoolId = 'retry-school'
  const profile = { ...recipient, id: 'retry-profile', subjectId: 'retry-account' }
  const calls: string[] = []
  let reject = true
  const typed = createNotifyRuntimeFromDrizzle({
    db: handles[0]!.db,
    env: {},
    email: runtime.email,
    sms: runtime.sms,
    fcm: runtime.fcm,
    resolveSchoolRecipient: async () => ({ schoolId, recipient: profile, preferences: { channels: { push: true } } }),
    adapters: { businessPhone: {}, invitationPhone: {}, businessPush: {
      async sendBusinessPush({ destination }) {
        calls.push(destination)
        return reject && destination === 'device-b' ? { status: 'rejected', retryable: true, reason: 'busy' } : { status: 'accepted' }
      },
    } },
  })
  const port = createNotifyNotificationGateway({ runtime: typed })
  for (const installationId of ['device-a', 'device-b'])
    await port.registerPushDevice!({ schoolId, subjectId: profile.subjectId, profileId: profile.id, profileKind: 'guardian', appId: 'guardian', installationId, token: installationId, provider: 'fcm' })
  await port.enqueue({ ...intent('push-retry'), schoolId, recipients: [profile], enablePush: true, enableEmail: false })
  await drainPendingSchoolNotifications(typed)
  expect([...calls].sort()).toEqual(['device-a', 'device-b'])
  reject = false
  await runtime.sql.execute('UPDATE notify.jobs SET next_attempt_at=NULL WHERE delivery_id=$1 AND tenant=$2', ['push-retry', schoolId])
  await drainPendingSchoolNotifications(typed)
  await drainPendingSchoolNotifications(typed)
  expect(calls.sort()).toEqual(['device-a', 'device-b', 'device-b'])
  expect(await runtime.sql.query('SELECT destination,status FROM notify.delivery_attempts WHERE subject_id=$1 ORDER BY destination,status', [profile.subjectId])).toEqual([
    { destination: 'device-a', status: 'sent' },
    { destination: 'device-b', status: 'failed' },
    { destination: 'device-b', status: 'sent' },
  ])
})
