import assert from 'node:assert/strict'
import { notificationBinding } from '../bindings/notifications'
import { profileMail } from '../bindings/profile-mail'
import { inspectDelivery } from '../../edaya_backend/package/domain-service/src/capabilities/notifications/inspection/read-model'
import type { InspectionContext } from '../../edaya_backend/package/domain-service/src/capabilities/notifications/inspection/read-model'

const at = '2026-10-29T09:45:13.120Z'
const stamps = { createdAt: at, updatedAt: at }
const text = { title: 'Class update', body: 'À lire '.repeat(60) }
const recipient = {
  schoolId: 'eden',
  subjectId: 'owner',
  recipientKind: 'guardian',
  recipientId: 'guardian-id',
}
const notice = {
  ...stamps,
  ...text,
  ...recipient,
  id: 'notice',
  announcementId: 'news',
  status: 'sent',
  sentAt: at,
}
const phone = '+2250100000012'
const provider = { destination: phone, providerMessageId: 'reference-1' }
const trail = {
  snapshot: {
    ...text,
    language: 'fr',
    smsBody: 'Read on EDaya',
    parameters: { subject: 'Class update' },
  },
  job: { ...stamps, status: 'sent' },
  channels: [
    {
      subjectId: 'owner',
      channel: 'email',
      status: 'sent',
      destination: 'guardian@example.test',
      attempts: [],
    },
    {
      subjectId: 'owner',
      channel: 'sms',
      method: 'whatsapp',
      status: 'sent',
      currentAttemptId: 'attempt-1',
      attempts: [
        {
          ...stamps,
          attemptId: 'attempt-1',
          method: 'whatsapp',
          status: 'sent',
          ...provider,
          receipts: ['failed', 'delivered', 'read'].map((status) => ({
            ...provider,
            occurredAt: at,
            status,
          })),
        },
      ],
    },
    {
      subjectId: 'owner',
      channel: 'push:guardian:private-device',
      status: 'sending',
      attempts: [],
    },
    {
      subjectId: 'different',
      channel: 'email',
      status: 'failed',
      destination: 'different@example.test',
      attempts: [],
    },
  ],
}
export const notices = [
  { message: notice, trail },
  { message: { ...notice, id: 'archive', status: 'read', readAt: at } },
  { message: { ...notice, id: 'chat', eventKey: 'conversation.message' } },
  {
    message: {
      ...notice,
      id: 'teacher-note',
      subjectId: 't-account',
      recipientId: 'teacher-id',
      recipientKind: 'teacher',
    },
  },
  { message: { ...notice, id: 'old-account', subjectId: 'revoked' } },
]
export const outside = {
  message: { ...notice, id: 'outside', schoolId: 'other' },
}
async function expected(reveal: boolean) {
  const { snapshot, job, channels } = trail
  const context = {
    deliveries: { findById: async () => notice },
    inspection: {
      readDeliveryTrails: async () => [
        {
          ...stamps,
          schoolId: 'eden',
          deliveryId: notice.id,
          jobStatus: job.status,
          content: snapshot,
          locale: snapshot.language,
          templateVariables: snapshot.parameters,
          channels,
        },
      ],
    },
    revealsContact: async () => reveal,
  }
  const dated = JSON.parse(
    JSON.stringify({
      notice,
      events: await context.inspection.readDeliveryTrails(),
    }),
    (k, v) => (k.endsWith('At') ? new Date(v) : v),
  )
  const result = await inspectDelivery(
    {
      ...context,
      deliveries: { findById: async () => dated.notice },
      inspection: { readDeliveryTrails: async () => dated.events },
    } as unknown as InspectionContext,
    notice.id,
  )
  return JSON.parse(JSON.stringify(result))
}
export async function adminNotices(op, limited) {
  const q = { deliveryId: 'notice', schoolId: 'eden' }
  const log = await op.inspectNotificationDelivery(q)
  assert.deepEqual(log, await expected(false))
  assert.doesNotMatch(
    JSON.stringify(log),
    /private-device|subjectId|different@example|guardian@example|2250100000012/,
  )
  const page = await op.listNotificationDeliveries({
    schoolId: 'eden',
    limit: 1,
    channel: 'whatsapp',
    outcome: 'read',
  })
  assert.deepEqual(
    page.items.map((row) => row.id),
    ['notice'],
  )
  assert.ok(page.nextOffset > 1)
  assert.deepEqual(
    await op.listNotificationDeliveries({
      schoolId: 'eden',
      offset: page.nextOffset,
      limit: 1,
      channel: 'whatsapp',
      outcome: 'read',
    }),
    { items: [] },
  )
  assert.deepEqual(
    await op.listNotificationDeliveries({ channel: 'email', outcome: 'read' }),
    { items: [] },
  )
  assert.deepEqual(
    (await op.listNotificationDeliveries({ schoolId: 'other' })).items.map(
      (row) => row.id,
    ),
    ['outside'],
  )
  assert.equal(
    (await op.inspectNotificationDelivery({ deliveryId: 'archive' })).detail,
    'summary_only',
  )
  await assert.rejects(
    op.inspectNotificationDelivery({ ...q, schoolId: 'other' }),
    { status: 403 },
  )
  await assert.rejects(limited.listNotificationDeliveries({}), { status: 403 })
  await assert.rejects(limited.inspectNotificationDelivery(q), { status: 403 })
}
export async function schoolNotices(staff, teacher, guardian) {
  const info = { deliveryId: 'notice' }
  assert.deepEqual(
    await staff.queries.getNotificationDeliveryInspection(info),
    await expected(true),
  )
  const page = await staff.queries.listNotificationDeliveries({
    recipientKind: 'guardian',
    announcementId: 'news',
    from: at,
    to: at,
  })
  assert.equal(page.items.length, 4)
  assert.ok(page.items.every((item) => item.schoolId === 'eden'))
  assert.doesNotMatch(
    JSON.stringify(page),
    /example.test|subjectId|private-device/,
  )
  await assert.rejects(
    staff.queries.getNotificationDeliveryInspection({ deliveryId: 'outside' }),
    { status: 403 },
  )
  await assert.rejects(guardian.queries.listNotificationDeliveries({}), {
    status: 403,
  })
  await assert.rejects(
    teacher.queries.getNotificationDeliveryInspection(info),
    { status: 403 },
  )
  await assert.rejects(teacher.commands.markDeliveryRead(info), { status: 403 })
  await assert.rejects(
    guardian.commands.markDeliveryRead({ deliveryId: 'old-account' }),
    { status: 403 },
  )
  const messages = guardian.entities.messageDeliveries
  assert.deepEqual(await messages.count({}), { count: 3 })
  assert.deepEqual((await messages.list({})).map((m) => m.id).sort(), [
    'archive',
    'chat',
    'notice',
  ])
  assert.deepEqual(
    await messages.one({ id: 'notice' }),
    await messages.get('notice'),
  )
  assert.equal((await messages.get('notice')).body, text.body)
  const inbox = await guardian.queries.getDeliveryInbox({ limit: 1 })
  assert.equal(inbox.unreadCount, 1)
  assert.equal(inbox.items[0].preview, text.body.slice(0, 320))
  assert.deepEqual(JSON.parse(inbox.nextCursor), [
    '2026-10-29T09:45:13.120000Z',
    'notice',
  ])
  const more = await guardian.queries.getDeliveryInbox({
    limit: 1,
    cursor: inbox.nextCursor,
  })
  assert.equal(more.nextCursor, null)
  assert.equal(more.unreadCount, 1)
  assert.equal(more.items[0].id, 'archive')
  await assert.rejects(
    guardian.queries.getDeliveryInbox({ cursor: 'broken' }),
    { status: 400 },
  )
  await assert.rejects(staff.queries.getDeliveryInbox({}), { status: 403 })
  const readAt = '2026-10-29T10:45:00.000Z'
  const read = await guardian.commands.markDeliveryRead({ ...info, readAt })
  assert.equal(read.readAt, readAt)
  assert.equal(read.status, 'read')
  assert.deepEqual(await guardian.commands.markDeliveryRead(info), read)
  assert.deepEqual(await messages.get('notice'), read)
  assert.equal((await guardian.queries.getDeliveryInbox({})).unreadCount, 0)
  assert.equal(
    (await guardian.commands.markDeliveryRead({ deliveryId: 'chat' })).status,
    'read',
  )
  console.log(
    'PASS notification log matches pinned inspection including nested masking, retention, receipts and personal inbox pagination',
  )
}
export async function workflowNotices(
  staff,
  teacher,
  guardian,
  source,
  studentId,
) {
  const all = (await staff.entities.messageDeliveries.list({})).filter((v) =>
    v.id.startsWith('delivery:v2:'),
  )
  const actual = all.filter(
    (v) => v.eventKey !== 'conversation.message' && !v.announcementId,
  )
  const chats = all.filter((v) => v.eventKey === 'conversation.message')
  assert.ok(chats.some((v) => v.recipientKind === 'guardian'))
  assert.ok(chats.some((v) => v.recipientKind === 'teacher'))
  assert.ok(chats.some((v) => v.recipientKind === 'staff'))
  assert.ok(
    chats.every((v) => v.title === 'EDAYA' && v.body === 'Nouveau message'),
  )
  assert.equal(new Set(all.map((v) => v.id)).size, all.length)
  const key = (v: any) => {
    assert.ok(
      v.id.startsWith(
        'delivery:v2:eden:' + encodeURIComponent(v.sourceKey) + ':',
      ),
    )
    assert.equal(v.schoolId, 'eden')
    const source = v.sourceKey
      .replace(/^teacher_correction:[^:]+:/, 'teacher_correction:id:')
      .replace(/^student_photo\.(\w+):.+$/, 'student_photo.$1:id')
      .replace(
        /^report_card\.published:bulletin:.+$/,
        'report_card.published:bulletin:id',
      )
      .replace(/^attendance.recorded:s2:/, 'attendance.recorded:s1:')
    return JSON.stringify([
      v.eventKey,
      source,
      v.recipientKind,
      v.recipientId,
      v.title.replaceAll('Ann Test', 'Ben Test'),
      v.body.replaceAll('Ann Test', 'Ben Test'),
    ])
  }
  const included = (v: any) =>
    !v.announcementId &&
    (!v.eventKey.startsWith('teacher_correction.') ||
      ['Addition', 'Transcription', 'Add context', 'Clarification'].includes(
        v.body.split(' · ').at(-1),
      )) &&
    !['incident.recorded'].includes(v.eventKey) &&
    (v.eventKey !== 'attendance.recorded' || v.sourceKey.endsWith(':absent'))
  const compare = (v: any[]) => v.filter(included).map(key).sort()
  const a = compare(actual),
    b = compare(source.filter((v) => v.eventKey !== 'attendance.recorded'))
  assert.ok(
    actual.every(
      (v) =>
        v.eventKey !== 'attendance.recorded' ||
        !v.sourceKey.startsWith('attendance.recorded:' + studentId + ':'),
    ),
  )
  assert.deepEqual(
    {
      unexpected: a.filter((x) => !b.includes(x)),
      missing: b.filter((x) => !a.includes(x)),
    },
    { unexpected: [], missing: [] },
  )
  assert.deepEqual(a, b)
  const inbox = await guardian.queries.getDeliveryInbox({ limit: 100 })
  const own = await teacher.queries.getDeliveryInbox({ limit: 100 })
  for (const row of actual.filter((v) => v.recipientKind !== 'staff')) {
    const list = row.recipientKind === 'teacher' ? own : inbox
    assert.equal(list.items.find((v) => v.id === row.id)?.preview, row.body)
  }
  assert.ok(
    chats.every(
      (v) => ![...own.items, ...inbox.items].some((item) => item.id === v.id),
    ),
  )
  console.log(
    'PASS durable family notices, correction reviewers, locale, preference filters and private thread alerts compared with TypeScript',
  )
}
export function localDelivery() {
  const accepted: any[] = []
  const invites: any[] = []
  const snapshots: any[] = []
  const availability = {
    adapters: [
      {
        purpose: 'business' as const,
        channel: 'email' as const,
        healthy: true,
        configured: true,
        recentRejections: 0,
      },
    ],
    whatsappVariants: [],
  }
  return {
    invite: profileMail('https://staff.test', async (input) => {
      invites.push(input)
      return 'accepted'
    }),
    handle: notificationBinding(
      {
        availability: async () => availability,
        preview: async (request) => {
          snapshots.push(request)
          return request.channel === 'email'
            ? {
                available: true,
                content: {
                  subject: request.message.subject,
                  html: request.message.body,
                },
              }
            : { available: true, content: { text: request.message.body } }
        },
      },
      async (req: Request) => {
        assert.equal(new URL(req.url).pathname, '/deliver')
        const input: any = await req.json()
        accepted.push(input)
        assert.equal(
          new Set(accepted.map((v) => v.idempotencyKey)).size,
          accepted.length,
        )
        return Response.json({
          status: 'delivered',
          providerMessageId: 'receipt-' + accepted.length,
        })
      },
    ),
    async verify(staff, guardian, drain) {
      const a = guardian.authorization
      const queries = staff.queries
      const preview = {
        channel: 'email',
        event: 'attendance.recorded',
        locale: 'en',
      }
      await assert.rejects(
        guardian.queries.getNotificationTemplatePreview(preview),
        { status: 403 },
      )
      assert.equal(snapshots.length, 0)
      assert.deepEqual(
        (await queries.getSchoolNotificationConfiguration({})).availability,
        availability,
      )
      const email = await queries.getNotificationTemplatePreview(preview)
      assert.match(email.content.subject, /Awa Traoré/)
      assert.match(email.content.html, /Mathematics/)
      const invite = await queries.getNotificationTemplatePreview({
        channel: 'sms',
        event: 'account_invitation',
        locale: 'fr',
      })
      assert.equal(invite.available, true)
      assert.equal(snapshots[1].message.invitationId, 'preview')
      assert.equal(accepted.length + invites.length, 0)
      const methods = {
        business: ['sms', 'whatsapp'],
        invitation: ['sms', 'whatsapp'],
      }
      assert.deepEqual(await queries.getSchoolMessagingMethods({}), methods)
      const destination = '+2250102030405'
      assert.deepEqual(
        (await queries.getInvitationPhoneOptions({ destination })).methods,
        [],
      )
      const policy = { allowed: ['sms', 'whatsapp'], default: 'whatsapp' }
      await staff.commands.updateSchoolNotificationConfiguration({
        schoolId: 'eden',
        defaultLocale: 'en',
        phonePolicy: { business: policy, invitation: policy },
      })
      assert.deepEqual(
        (await queries.getInvitationPhoneOptions({ destination })).methods,
        ['whatsapp', 'sms'],
      )
      const preferences = await a.updateBusinessPreferences({
        phoneMethod: 'whatsapp',
      })
      assert.deepEqual(preferences.methods, methods.business)
      assert.equal(preferences.defaultMethod, 'whatsapp')
      const g = await staff.commands.registerGuardian({
        id: 'sms-family',
        requestId: 'new-sms-family',
        schoolId: 'eden',
        firstName: 'Erin',
        lastName: 'Key',
        phone: destination,
        sendAccountInvitation: false,
      })
      const phone = await staff.commands.sendAccountInvitation({
        kind: 'guardian',
        targetId: g.id,
        contactChannel: 'phone',
        contactValue: destination,
      })
      assert.equal(phone.invitation.phoneMethod, 'whatsapp')
      assert.ok(!phone.invitation.contactValue.includes(destination))
      const sent = await staff.commands.resendAccountInvitation({
        invitationId: phone.invitation.id,
      })
      assert.equal(sent.invitation.phoneMethod, 'whatsapp')
      await drain()
      await drain()
      assert.equal(invites.length, 1)
      assert.equal(invites[0].contactChannel, 'phone')
      assert.equal(invites[0].phoneMethod, 'whatsapp')
      assert.equal(invites[0].locale, 'en')
      assert.equal(invites[0].destination, destination)
      console.log(
        'PASS authorized external previews, adapter availability, selected messaging methods and localized phone invitation',
      )

      await a.updateBusinessPreferences({ pushEnabled: true })
      for (const token of ['expired-device', 'fresh-device']) {
        await guardian.commands.registerPushDevice({
          provider: 'fcm',
          appId: 'guardian',
          installationId: 'test-installation',
          token,
        })
      }
      const announcementId = 'delivery-trial'
      await staff.commands.createAnnouncement({
        id: announcementId,
        schoolId: 'eden',
        title: 'Activities',
        content: 'Pickup at <main> & park.',
      })
      await staff.commands.addTarget({
        id: 'one-guardian',
        announcementId,
        targetKind: 'guardian',
        targetId: 'guardian-id',
      })
      await staff.commands.publishAnnouncement({ announcementId })
      await staff.commands.publishAnnouncement({ announcementId })
      const [message] = await guardian.entities.messageDeliveries.list({
        announcementId,
      })
      const q = { deliveryId: message.id }
      let result
      for (let i = 0; i < 80; i++) {
        result = await staff.queries.getNotificationDeliveryInspection(q)
        if (result.job?.status === 'sent') break
        await Bun.sleep(100)
      }
      assert.equal(result.job?.status, 'sent', JSON.stringify(result))
      assert.deepEqual(
        accepted.map((v) => v.method),
        ['email', 'push'],
      )
      assert.equal(accepted[0].destination, 'test-user@example.com')
      assert.equal(
        accepted[0].content.language,
        'fr',
        'account language wins over school default',
      )
      assert.equal(
        accepted[0].content.emailBody,
        '<p>Pickup at &lt;main&gt; &amp; park.</p>',
      )
      assert.equal(accepted[1].destination, 'fresh-device')
      assert.equal(accepted[1].provider, 'fcm')
      assert.doesNotMatch(
        JSON.stringify(result),
        /fresh-device|test-installation/,
      )
      assert.deepEqual(
        result.channels.map((v) => v.confirmation),
        ['confirmed_delivered', 'confirmed_delivered'],
      )
      assert.equal(
        (await guardian.entities.messageDeliveries.get(message.id)).status,
        'sent',
      )
      console.log(
        'PASS school alarm, email, current push device, provider receipts, repeat publication and private token handling',
      )
      return q
    },
  }
}
