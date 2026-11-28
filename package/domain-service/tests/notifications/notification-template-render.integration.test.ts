import type { SchoolNotificationTemplates } from '@edaya/core'
import { describe, expect, test } from 'bun:test'
import { NotificationTemplateService } from '../../src/capabilities/notifications/templates/notification-template-service'
import { renderTemplateString } from '../../src/capabilities/notifications/templates/render'
import { renderInvitationContent } from '../../src/capabilities/notifications/templates/render-enqueue-content'
import { seedSchoolNotificationTemplates } from '../../src/capabilities/notifications/templates/seed-school-notification-templates'
import { createStore } from '../support/create-test-app'

describe('notification template render', () => {
  test('substitutes known variables and leaves unknown placeholders', () => {
    expect(renderTemplateString(
      'Hello {{studentName}}, due {{dueDate}}',
      { studentName: 'Ada' },
    )).toBe('Hello Ada, due {{dueDate}}')
  })

  test('renders platform wording in the requested language', () => {
    const service = new NotificationTemplateService({})
    const variables = { studentName: 'Ada Lovelace', periodName: 'Term 2', classGroupName: '6ème A' }
    expect(service.render({ templateKey: 'report_card.published', channel: 'in_app', locale: 'en', variables })).toEqual({
      title: 'Report card — Ada Lovelace',
      subject: 'Report card — Ada Lovelace',
      body: 'Term 2 results for 6ème A are available.',
    })
    expect(service.render({ templateKey: 'report_card.published', channel: 'in_app', locale: 'fr', variables }).body)
      .toBe('Les résultats de Term 2 pour 6ème A sont disponibles.')
  })

  test('renders invitations in the school default language without raw links', async () => {
    const store = createStore<SchoolNotificationTemplates>([])
    await seedSchoolNotificationTemplates({ schoolNotificationTemplates: store }, 'school-1')
    const service = new NotificationTemplateService({ schoolNotificationTemplates: store })
    const variables = { inviteeName: 'Paul Martin', schoolName: 'EDaya Central', inviteUrl: '{{inviteUrl}}', expiresAt: '2026-07-01T00:00:00.000Z', actorKind: 'staff' }

    const french = await renderInvitationContent(service, { schoolId: 'school-1', variables })
    expect(french.locale).toBe('fr')
    expect(french.emailSubject).toBe('Invitation à rejoindre EDaya Central sur EDaya')
    expect(french.emailBody).toContain('Paul Martin')
    expect(french.emailBody).not.toMatch(/https?:\/\/|<a\b/i)

    const row = (await store.findById('school-1'))!
    await store.save(row.copyWith({ defaultLocale: 'en' }))
    const english = await renderInvitationContent(service, { schoolId: 'school-1', variables })
    expect(english.locale).toBe('en')
    expect(english.emailSubject).toBe('You\'re invited to join EDaya Central on EDaya')
  })
})

describe('seedSchoolNotificationTemplates', () => {
  test('inserts default settings once and is idempotent', async () => {
    const store = createStore<SchoolNotificationTemplates>([])
    const repositories = { schoolNotificationTemplates: store }

    await seedSchoolNotificationTemplates(repositories, 'school-1')
    await seedSchoolNotificationTemplates(repositories, 'school-1')

    const rows = await store.list()
    expect(rows).toHaveLength(1)
    expect(rows[0]?.schoolId).toBe('school-1')
    expect(rows[0]?.defaultLocale).toBe('fr')
    expect(rows[0]?.announcementPublished).toEqual({ enable_email: true, enable_push: true, enable_sms: false })
  })
})
