import type { NotificationAvailability, NotificationMessagingPort, NotificationPreviewRequest } from '@edaya/core'
import { RecordingNotificationGateway } from '@edaya/core/testing'
import { describe, expect, test } from 'bun:test'
import { seedSchoolNotificationTemplates } from '../../../src/capabilities/notifications/templates/seed-school-notification-templates'
import { createTestApp } from '../../support/create-test-app'

const availability: NotificationAvailability = { adapters: [{ purpose: 'business', channel: 'email', configured: true, healthy: true, recentRejections: 0 }], whatsappVariants: [] }

function gatewayWithMessaging() {
  const requests: NotificationPreviewRequest[] = []
  const messaging: NotificationMessagingPort = {
    availability: async () => availability,
    preview: async (request) => {
      requests.push(request)
      return { available: true, content: { subject: request.message.subject, text: request.message.body } }
    },
  }
  const gateway = Object.assign(new RecordingNotificationGateway(), { messaging })
  return { gateway, requests }
}

describe('NotificationPreviewWorkflow', () => {
  test('configuration returns settings with adapter availability', async () => {
    const { gateway } = gatewayWithMessaging()
    const { app: service, schoolRepositories } = await createTestApp(undefined, { notificationGateway: gateway })
    await seedSchoolNotificationTemplates(schoolRepositories, 'school')

    const configuration = await service.getSchoolNotificationConfiguration()
    expect(configuration.settings).toMatchObject({ schoolId: 'school', defaultLocale: 'fr', incidentRecorded: { enable_email: true, enable_push: true, enable_sms: false } })
    expect(typeof configuration.settings.updatedAt).toBe('string')
    expect(configuration.availability).toEqual(availability)
  })

  test('previews render sample values in the requested language through the sending adapter', async () => {
    const { gateway, requests } = gatewayWithMessaging()
    const { app: service, schoolRepositories } = await createTestApp(undefined, { notificationGateway: gateway })
    await seedSchoolNotificationTemplates(schoolRepositories, 'school')

    const inbox = await service.getNotificationTemplatePreview({ event: 'attendance.recorded', channel: 'inbox', locale: 'en' })
    expect(inbox).toMatchObject({ available: true, content: { title: 'Awa Traoré — Absent' } })
    expect(inbox).toMatchObject({ content: { text: expect.stringContaining(' at ') } })

    const email = await service.getNotificationTemplatePreview({ event: 'attendance.recorded', channel: 'email', locale: 'fr' })
    expect(email).toMatchObject({ event: 'attendance.recorded', channel: 'email', locale: 'fr', available: true })
    expect(requests[0]).toMatchObject({ purpose: 'business', channel: 'email', message: { locale: 'fr', eventKey: 'attendance.recorded', subject: 'Awa Traoré — Absent', plainText: expect.stringContaining(' le ') } })

    await service.getNotificationTemplatePreview({ event: 'account_invitation', channel: 'sms', locale: 'en' })
    expect(requests[1]).toMatchObject({ purpose: 'invitation', channel: 'sms', message: { locale: 'en', inviteeName: 'Moussa Diallo' } })

    expect(await service.getNotificationTemplatePreview({ event: 'account_invitation', channel: 'push', locale: 'fr' }))
      .toMatchObject({ available: false, reason: 'CHANNEL_NOT_USED_FOR_INVITATIONS' })
  })

  test('previews save nothing and create no delivery', async () => {
    const { gateway } = gatewayWithMessaging()
    const { app: service, schoolRepositories } = await createTestApp(undefined, { notificationGateway: gateway })
    await seedSchoolNotificationTemplates(schoolRepositories, 'school')
    const before = await schoolRepositories.schoolNotificationTemplates.findById('school')

    for (const channel of ['inbox', 'email', 'push', 'sms', 'whatsapp'] as const)
      await service.getNotificationTemplatePreview({ event: 'incident.recorded', channel, locale: 'en' })

    expect(gateway.enqueued).toHaveLength(0)
    expect((await schoolRepositories.messageDeliveries.list()).length).toBe(0)
    expect((await schoolRepositories.schoolNotificationTemplates.findById('school'))?.updatedAt).toEqual(before?.updatedAt)
  })
})
