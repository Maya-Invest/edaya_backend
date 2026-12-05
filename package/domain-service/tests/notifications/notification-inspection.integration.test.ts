import type { SchoolScopedActorMetadata } from '@edaya/authorization'
import type { GrantScope, NotificationGatewayPort } from '@edaya/core'
import { ActorAssuranceLevel, AuthorizationError, createPlatformActorMetadata, createStaffActorMetadata } from '@edaya/authorization'
import { MessageDelivery, MessageDeliveryRecipientKind, MessageDeliveryStatus, Permission, PlatformUser, StaffPermissionAssignment } from '@edaya/core'
import { afterEach, beforeEach, describe, expect, test } from 'bun:test'
import { buildNotifyJobId, createNotifyNotificationGateway, createNotifyRuntimeFromDrizzle, recordSchoolPhoneReceipt } from '../../../adaptor-notify/src'
import { PostgresCommandJournal } from '../../../adaptor-postgres/src/stores/command-journal-store'
import { seedAuthorizationRelationships } from '../../../adaptor-postgres/tests/support/authorization-database'
import { usePooledDatabases } from '../../../adaptor-postgres/tests/support/pooled-database'
import { SchoolApplication } from '../../src/services/school-application'
import { testFileStorage } from '../support/test-file-storage'

const { createAuthorizationDatabase, releaseDatabase } = usePooledDatabases()

const guardian = MessageDeliveryRecipientKind.Guardian
const staff = MessageDeliveryRecipientKind.Staff
const GUARDIAN_PHONE = '+2250700000001'
const GUARDIAN_EMAIL = 'guardian@example.test'

interface ChannelSeed { channel: string, status: string, method?: string, destination?: string, providerMessageId?: string, failureReason?: string, attempt?: string }

describe('notification delivery inspection', () => {
  let fixture: Awaited<ReturnType<typeof createAuthorizationDatabase>>
  let gateway: NotificationGatewayPort
  let application: SchoolApplication
  // Inspection only reads and audits; transports are never called.
  const unused = async (): Promise<never> => {
    throw new Error('transport not used by inspection')
  }
  const runtime = () => createNotifyRuntimeFromDrizzle({ db: fixture.connection, env: {}, log: () => {}, email: { send: unused }, sms: { implemented: false, send: unused } })

  async function delivery(id: string, schoolId: string, recipientKind: MessageDeliveryRecipientKind, recipientId: string, extra: Partial<ConstructorParameters<typeof MessageDelivery>[0]> = {}) {
    await fixture.repositories.messageDeliveries.save(new MessageDelivery({
      id,
      schoolId,
      subjectId: `login-${recipientId}`,
      recipientKind,
      recipientId,
      eventKey: 'incident.recorded',
      sourceKey: `incident.recorded:${id}:student-a`,
      title: 'Incident',
      body: 'An incident was recorded',
      status: MessageDeliveryStatus.Sent,
      sentAt: new Date('2026-11-02T08:00:00Z'),
      createdAt: new Date('2026-11-02T08:00:00Z'),
      ...extra,
    }))
  }

  async function job(deliveryId: string, schoolId: string, subjectId: string, channels: ChannelSeed[]) {
    const key = buildNotifyJobId('school', schoolId, deliveryId)
    await fixture.db.query(`INSERT INTO notify.jobs (idempotency_key, tenant, job_kind, event_key, title, body, email_subject, email_body, sms_body, metadata, delivery_id, status)
      VALUES ($1,$2,'school','incident.recorded','Incident','Push copy','Email subject','Email copy','SMS copy',$3,$4,'sent')`, [key, schoolId, JSON.stringify({ templateVariables: JSON.stringify({ student: 'Awa' }) }), deliveryId])
    for (const row of channels) {
      await fixture.db.query(`INSERT INTO notify.job_recipients (idempotency_key, subject_id, channel, status, provider_message_id, failure_reason, attempt_id, method, destination)
        VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)`, [key, subjectId, row.channel, row.status, row.providerMessageId ?? null, row.failureReason ?? null, row.attempt ?? null, row.method ?? null, row.destination ?? null])
    }
  }

  async function grant(staffId: string, permission: Permission, scopes: GrantScope[] = [{ kind: 'school' }]) {
    await fixture.repositories.staffPermissionAssignments.save(new StaffPermissionAssignment({ id: `${staffId}-${permission}`, schoolId: 'school-a', academicYearId: 'year-a', staffId, permission, scopes }))
  }

  const staffActor = createStaffActorMetadata({ schoolId: 'school-a', subjectId: 'person-a', staffMemberId: 'staff-a', academicYearId: 'year-a', requestId: 'inspection', authenticatedAt: new Date(), assuranceLevel: ActorAssuranceLevel.Strong })
  const service = (actor: SchoolScopedActorMetadata = staffActor) => application.forActor(actor)

  beforeEach(async () => {
    fixture = await createAuthorizationDatabase()
    await seedAuthorizationRelationships(fixture.db)
    gateway = createNotifyNotificationGateway({ runtime: runtime() })
    application = new SchoolApplication({ commandJournal: new PostgresCommandJournal(), repositories: fixture.repositories, atomicExecution: fixture.atomic, notificationGateway: gateway, fileStorage: testFileStorage })

    // Email, SMS and push: provider accepted, no receipts.
    await delivery('d-multi', 'school-a', guardian, 'guardian-a')
    await job('d-multi', 'school-a', 'login-guardian-a', [
      { channel: 'email', status: 'sent', method: 'email', destination: GUARDIAN_EMAIL, providerMessageId: 'cf-1', attempt: 'a-email' },
      { channel: 'sms', status: 'sent', method: 'sms', destination: GUARDIAN_PHONE, providerMessageId: 'at-1', attempt: 'a-sms' },
      { channel: 'push:guardian:device-1', status: 'sent', method: 'push', destination: 'installation-1234', providerMessageId: 'fcm-1', attempt: 'a-push' },
    ])
    // WhatsApp with delivered + read receipts, and one with delivered only.
    await delivery('d-wa-read', 'school-a', guardian, 'guardian-a', { createdAt: new Date('2026-11-03T08:00:00Z') })
    await job('d-wa-read', 'school-a', 'login-guardian-a', [{ channel: 'sms', status: 'sent', method: 'whatsapp', destination: GUARDIAN_PHONE, attempt: 'a-wa-read' }])
    await delivery('d-wa-delivered', 'school-a', guardian, 'guardian-a', { createdAt: new Date('2026-11-04T08:00:00Z') })
    await job('d-wa-delivered', 'school-a', 'login-guardian-a', [{ channel: 'sms', status: 'sent', method: 'whatsapp', destination: GUARDIAN_PHONE, attempt: 'a-wa-delivered' }])
    const sql = runtime().sql
    await recordSchoolPhoneReceipt(sql, { id: 'r1', attemptId: 'a-wa-read', messageId: 'wamid.read', destination: GUARDIAN_PHONE, status: 'delivered', timestamp: Date.parse('2026-11-03T08:01:00Z') })
    await recordSchoolPhoneReceipt(sql, { id: 'r2', attemptId: 'a-wa-read', messageId: 'wamid.read', destination: GUARDIAN_PHONE, status: 'read', timestamp: Date.parse('2026-11-03T08:05:00Z') })
    await recordSchoolPhoneReceipt(sql, { id: 'r3', attemptId: 'a-wa-delivered', messageId: 'wamid.delivered', destination: GUARDIAN_PHONE, status: 'delivered', timestamp: Date.parse('2026-11-04T08:01:00Z') })
    // Bounce at submission, uncertain submission, skipped channel.
    await delivery('d-bounce', 'school-a', staff, 'staff-a', { status: MessageDeliveryStatus.Failed, sentAt: undefined, failureReason: 'EMAIL_ADDRESS_REJECTED' })
    await job('d-bounce', 'school-a', 'login-staff-a', [{ channel: 'email', status: 'rejected', method: 'email', destination: 'staff@example.test', failureReason: 'EMAIL_ADDRESS_REJECTED', attempt: 'a-bounce' }])
    await delivery('d-uncertain', 'school-a', staff, 'staff-a')
    await job('d-uncertain', 'school-a', 'login-staff-a', [{ channel: 'sms', status: 'uncertain', method: 'sms', destination: '+2250700000009', failureReason: 'SMS_DELIVERY_UNCERTAIN', attempt: 'a-uncertain' }])
    await delivery('d-skipped', 'school-a', staff, 'staff-a')
    await job('d-skipped', 'school-a', 'login-staff-a', [{ channel: 'sms', status: 'cancelled', failureReason: 'method_unavailable' }])
    // Job aged out: only the MessageDelivery summary remains.
    await delivery('d-aged', 'school-a', guardian, 'guardian-a', { createdAt: new Date('2026-01-02T08:00:00Z') })
    // Another school, same login shape.
    await delivery('d-foreign', 'school-b', staff, 'staff-b')
    await job('d-foreign', 'school-b', 'login-staff-b', [{ channel: 'email', status: 'sent', method: 'email', destination: 'foreign@example.test', providerMessageId: 'cf-b', attempt: 'a-foreign' }])
  })
  afterEach(async () => releaseDatabase(fixture.db))

  test('access is denied without NOTIFICATION_LOG_READ, even with COMMUNICATION_READ', async () => {
    await grant('staff-a', Permission.COMMUNICATION_READ)
    await expect(service().listNotificationDeliveries()).rejects.toBeInstanceOf(AuthorizationError)
    await expect(service().getNotificationDeliveryInspection({ deliveryId: 'd-multi' })).rejects.toBeInstanceOf(AuthorizationError)
  })

  test('a school sees only its own deliveries', async () => {
    await grant('staff-a', Permission.NOTIFICATION_LOG_READ)
    const list = await service().listNotificationDeliveries()
    expect(list.items.map(item => item.id).sort()).toEqual(['d-aged', 'd-bounce', 'd-multi', 'd-skipped', 'd-uncertain', 'd-wa-delivered', 'd-wa-read'])
    expect(list.items.every(item => item.schoolId === 'school-a')).toBe(true)
    await expect(service().getNotificationDeliveryInspection({ deliveryId: 'd-foreign' })).rejects.toBeInstanceOf(AuthorizationError)
  })

  test('contacts are masked unless the staff member can read the recipient profile', async () => {
    await grant('staff-a', Permission.NOTIFICATION_LOG_READ)
    const masked = await service().getNotificationDeliveryInspection({ deliveryId: 'd-multi' })
    expect(masked.contactsMasked).toBe(true)
    const destinations = masked.channels.flatMap(channel => [channel.destination, ...channel.attempts.map(attempt => attempt.destination)])
    expect(destinations).toEqual(expect.arrayContaining(['g•••@example.test', '•••0001', '•••1234']))
    expect(JSON.stringify(masked)).not.toContain(GUARDIAN_EMAIL)
    expect(JSON.stringify(masked)).not.toContain(GUARDIAN_PHONE)
    const receipts = (await service().getNotificationDeliveryInspection({ deliveryId: 'd-wa-read' })).channels[0]!.attempts[0]!.receipts
    expect(receipts.map(receipt => receipt.destination)).toEqual(['•••0001', '•••0001'])

    await grant('staff-a', Permission.PARENT_READ, [{ kind: 'all', grain: 'student' }])
    const revealed = await service().getNotificationDeliveryInspection({ deliveryId: 'd-multi' })
    expect(revealed.contactsMasked).toBe(false)
    expect(revealed.channels.find(channel => channel.channel === 'email')?.destination).toBe(GUARDIAN_EMAIL)
  })

  test('each channel reports a confirmation level backed by its evidence', async () => {
    await grant('staff-a', Permission.NOTIFICATION_LOG_READ)
    const levels = async (deliveryId: string) => (await service().getNotificationDeliveryInspection({ deliveryId })).channels.map(channel => [channel.channel, channel.confirmation, channel.failureCode ?? channel.skipReason ?? null])

    expect((await levels('d-multi')).sort()).toEqual([['email', 'accepted_only', null], ['push', 'accepted_only', null], ['sms', 'accepted_only', null]])
    expect(await levels('d-wa-read')).toEqual([['whatsapp', 'read', null]])
    expect(await levels('d-wa-delivered')).toEqual([['whatsapp', 'confirmed_delivered', null]])
    expect(await levels('d-bounce')).toEqual([['email', 'failed', 'EMAIL_ADDRESS_REJECTED']])
    expect(await levels('d-uncertain')).toEqual([['sms', 'uncertain', 'SMS_DELIVERY_UNCERTAIN']])
    expect(await levels('d-skipped')).toEqual([['sms', 'skipped', 'method_unavailable']])

    const read = await service().getNotificationDeliveryInspection({ deliveryId: 'd-wa-read' })
    expect(read.channels[0]).toMatchObject({ method: 'whatsapp', providerMessageId: 'wamid.read' })
    expect(read.channels[0]!.attempts[0]!.receipts.map(receipt => receipt.status)).toEqual(['delivered', 'read'])
    expect(read.snapshot).toMatchObject({ content: { push: { body: 'Push copy' }, email: { subject: 'Email subject' }, sms: { body: 'SMS copy' } }, whatsapp: { parameters: { student: 'Awa' } } })

    expect((await service().listNotificationDeliveries({ outcome: 'read' })).items.map(item => item.id)).toEqual(['d-wa-read'])
    expect((await service().listNotificationDeliveries({ channel: 'whatsapp' })).items.map(item => item.id)).toEqual(['d-wa-delivered', 'd-wa-read'])
    expect((await service().listNotificationDeliveries({ recipientKind: staff, outcome: 'failed' })).items.map(item => item.id)).toEqual(['d-bounce'])
    expect((await service().listNotificationDeliveries({ from: new Date('2026-11-03T00:00:00Z'), to: new Date('2026-11-03T23:59:59Z') })).items.map(item => item.id)).toEqual(['d-wa-read'])
    expect((await service().listNotificationDeliveries({ sourceKey: 'incident.recorded:d-skipped:student-a' })).items.map(item => item.id)).toEqual(['d-skipped'])
  })

  test('an aged-out delivery returns the summary only and says so', async () => {
    await grant('staff-a', Permission.NOTIFICATION_LOG_READ)
    const aged = await service().getNotificationDeliveryInspection({ deliveryId: 'd-aged' })
    expect(aged).toMatchObject({ detail: 'summary_only', channels: [], delivery: { id: 'd-aged', status: MessageDeliveryStatus.Sent } })
    expect(aged.notice).toContain('no longer stored')
    expect('snapshot' in aged).toBe(false)
    const row = (await service().listNotificationDeliveries()).items.find(item => item.id === 'd-aged')
    expect(row).toMatchObject({ detail: 'summary_only', channels: [] })
  })

  test('platform reads span schools, need notification_log.read, and are audited', async () => {
    const audits = () => fixture.db.query<{ operation: string, school_id: string | null, delivery_id: string | null, actor_id: string, actor_kind: string, result_count: number }>('SELECT operation, school_id, delivery_id, actor_id, actor_kind, result_count FROM notification_inspection_read_audit ORDER BY read_at, operation')
    const platform = (id: string) => createPlatformActorMetadata({ actorId: id, subjectId: `subject-${id}`, email: `${id}@example.test`, authenticatedAt: new Date(), requestId: 'platform' })
    await fixture.repositories.platformUsers.save(new PlatformUser({ id: 'support', subjectId: 'subject-support', email: 'support@example.test', isActive: true, createdBySubjectId: 'bootstrap', permissions: [Permission.PLATFORM_NOTIFICATION_LOG_READ] }))
    await fixture.repositories.platformUsers.save(new PlatformUser({ id: 'ops', subjectId: 'subject-ops', email: 'ops@example.test', isActive: true, createdBySubjectId: 'bootstrap', permissions: [Permission.PLATFORM_USER_READ] }))

    await expect(application.listPlatformNotificationDeliveries(platform('ops'), {})).rejects.toBeInstanceOf(AuthorizationError)
    await expect(application.getPlatformNotificationDeliveryInspection(platform('ops'), { deliveryId: 'd-foreign' })).rejects.toBeInstanceOf(AuthorizationError)
    expect((await audits()).rows).toEqual([])

    const all = await application.listPlatformNotificationDeliveries(platform('support'), {})
    expect(new Set(all.items.map(item => item.schoolId))).toEqual(new Set(['school-a', 'school-b']))
    const onlyB = await application.listPlatformNotificationDeliveries(platform('support'), { schoolId: 'school-b' })
    expect(onlyB.items.map(item => item.id)).toEqual(['d-foreign'])

    const foreign = await application.getPlatformNotificationDeliveryInspection(platform('support'), { deliveryId: 'd-foreign' })
    expect(foreign).toMatchObject({ detail: 'full', contactsMasked: true, delivery: { schoolId: 'school-b' } })
    expect(foreign.channels[0]).toMatchObject({ confirmation: 'accepted_only', destination: 'f•••@example.test' })
    await expect(application.getPlatformNotificationDeliveryInspection(platform('support'), { deliveryId: 'd-foreign', schoolId: 'school-a' })).rejects.toBeInstanceOf(AuthorizationError)

    expect((await audits()).rows).toEqual([
      { operation: 'list', school_id: null, delivery_id: null, actor_id: 'support', actor_kind: 'platform', result_count: 8 },
      { operation: 'list', school_id: 'school-b', delivery_id: null, actor_id: 'support', actor_kind: 'platform', result_count: 1 },
      { operation: 'detail', school_id: 'school-b', delivery_id: 'd-foreign', actor_id: 'support', actor_kind: 'platform', result_count: 1 },
    ])
    await fixture.db.query('UPDATE message_deliveries SET created_at=now()-interval \'1 day\'')
    await expect(application.deliveryTrend(platform('ops'), 7)).rejects.toBeInstanceOf(AuthorizationError)
    const trend = await application.deliveryTrend(platform('support'), 7)
    expect(trend.daily).toHaveLength(7)
    for (const outcome of ['failed', 'uncertain'] as const) {
      const matches = await application.listPlatformNotificationDeliveries(platform('support'), { outcome, from: new Date(trend.from), to: new Date(trend.to) })
      expect(matches.items.length).toBeGreaterThan(0)
      expect(trend.daily.reduce((sum, day) => sum + day[outcome], 0)).toBe(matches.items.length)
    }
  })
})
