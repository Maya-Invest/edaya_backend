import { describe, expect, test } from 'bun:test'
import {
  buildDefaultNotificationTemplateDocument,
} from '../../src/capabilities/notifications/templates/defaults/manifest'
import {
  schoolNotificationTemplateDocumentPatchSchema,
  schoolNotificationTemplateDocumentSchema,
} from '../../src/capabilities/notifications/templates/document-schema'
import {
  NOTIFICATION_TEMPLATE_FIELDS,
  NOTIFICATION_TEMPLATE_KEYS,
} from '../../src/capabilities/notifications/templates/keys'

describe('schoolNotificationTemplateDocumentSchema', () => {
  test('accepts the platform default document with all catalog keys', async () => {
    const document = await buildDefaultNotificationTemplateDocument()

    expect(() => schoolNotificationTemplateDocumentSchema.parse(document)).not.toThrow()
    expect(NOTIFICATION_TEMPLATE_KEYS).toHaveLength(Object.values(NOTIFICATION_TEMPLATE_FIELDS).length)
  })

  test('strips legacy copy from stored rows and fills missing events', () => {
    const parsed = schoolNotificationTemplateDocumentSchema.parse({
      announcementPublished: { enable_sms: true, rich_message: { subject: 'Hi', body: '<p>Hi</p>' } },
      accountInvitation: { simple_message: { body: 'Join' } },
    })
    expect(parsed.announcementPublished).toEqual({ enable_email: true, enable_push: true, enable_sms: true })
    expect(parsed.reportCardPublished).toEqual({ enable_email: true, enable_push: true, enable_sms: false })
    expect(parsed.accountInvitation).toEqual({})
    expect(parsed.defaultLocale).toBe('fr')
  })

  test('settings patches reject message wording', () => {
    expect(schoolNotificationTemplateDocumentPatchSchema.safeParse({ 'attendance.recorded': { enable_sms: true } }).success).toBe(true)
    expect(schoolNotificationTemplateDocumentPatchSchema.safeParse({ 'attendance.recorded': { base_message: { title: 'Hi' } } }).success).toBe(false)
    expect(schoolNotificationTemplateDocumentPatchSchema.safeParse({ account_invitation: { simple_message: { body: 'Hi' } } }).success).toBe(false)
    expect(schoolNotificationTemplateDocumentPatchSchema.safeParse({ defaultLocale: 'de' }).success).toBe(false)
  })
})
