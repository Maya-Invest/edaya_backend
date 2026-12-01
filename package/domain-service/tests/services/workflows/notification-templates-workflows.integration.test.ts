import type { SchoolNotificationTemplates } from '@edaya/core'
import { describe, expect, test } from 'bun:test'
import { buildDefaultNotificationTemplateDocument } from '../../../src/capabilities/notifications/templates/defaults/manifest'
import { mergeSchoolNotificationTemplateDocument } from '../../../src/capabilities/notifications/templates/merge-school-notification-templates'
import { seedSchoolNotificationTemplates } from '../../../src/capabilities/notifications/templates/seed-school-notification-templates'
import { createTestApp } from '../../support/create-test-app'

describe('NotificationTemplatesServiceWorkflow', () => {
  test('updateSchoolNotificationConfiguration changes language and channel switches only', async () => {
    const { app: service, schoolRepositories: repositories } = await createTestApp()
    await seedSchoolNotificationTemplates(repositories, 'school')

    const updated = await service.commands.updateSchoolNotificationConfiguration({
      schoolId: 'school',
      defaultLocale: 'en',
      events: { 'incident.recorded': { email: false, phone: true } },
    }) as SchoolNotificationTemplates

    expect(updated.defaultLocale).toBe('en')
    expect(updated.incidentRecorded).toEqual({ enable_email: false, enable_push: true, enable_sms: true })
    expect(updated.announcementPublished).toEqual({ enable_email: true, enable_push: true, enable_sms: false })
  })

  test('rejects a stale configuration update', async () => {
    const { app: service, schoolRepositories: repositories } = await createTestApp()
    await seedSchoolNotificationTemplates(repositories, 'school')
    const current = (await repositories.schoolNotificationTemplates.findById('school'))!

    await service.commands.updateSchoolNotificationConfiguration({ schoolId: 'school', defaultLocale: 'en', expectedUpdatedAt: current.updatedAt })
    await expect(service.commands.updateSchoolNotificationConfiguration({ schoolId: 'school', defaultLocale: 'fr', expectedUpdatedAt: current.updatedAt }))
      .rejects
      .toMatchObject({ code: 'NOTIFICATION_TEMPLATE_DOCUMENT_CONFLICT' })
  })

  test('the removed template commands fail with a stable code', async () => {
    const { app: service, schoolRepositories: repositories } = await createTestApp()
    await seedSchoolNotificationTemplates(repositories, 'school')

    await expect(service.commands.updateSchoolNotificationTemplates({ schoolId: 'school', templates: {} }))
      .rejects
      .toMatchObject({ code: 'NOTIFICATION_TEMPLATES_REMOVED' })
    await expect(service.commands.resetSchoolNotificationTemplates({ schoolId: 'school' }))
      .rejects
      .toMatchObject({ code: 'NOTIFICATION_TEMPLATES_REMOVED' })
  })
})

describe('mergeSchoolNotificationTemplateDocument', () => {
  test('merges switches and keeps unspecified ones', async () => {
    const defaults = await buildDefaultNotificationTemplateDocument()
    const merged = mergeSchoolNotificationTemplateDocument(defaults, { 'assessment.due_soon': { enable_push: false } })
    expect(merged.assessmentDueSoon).toEqual({ enable_email: true, enable_push: false, enable_sms: false })
    expect(merged.defaultLocale).toBe('fr')
  })
})
