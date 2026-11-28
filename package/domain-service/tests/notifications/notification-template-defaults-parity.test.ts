import { describe, expect, test } from 'bun:test'
import { buildDefaultNotificationTemplateDocument } from '../../src/capabilities/notifications/templates/defaults/manifest'
import { EVENT_NOTIFICATION_TEMPLATE_KEYS, NOTIFICATION_TEMPLATE_FIELDS } from '../../src/capabilities/notifications/templates/keys'

describe('notification settings defaults', () => {
  test('every event defaults to email and push, phone off, French', async () => {
    const document = await buildDefaultNotificationTemplateDocument()
    expect(document.defaultLocale).toBe('fr')
    expect(document.invitationSmsEnabled).toBe(false)
    for (const key of EVENT_NOTIFICATION_TEMPLATE_KEYS)
      expect(document[NOTIFICATION_TEMPLATE_FIELDS[key]]).toEqual({ enable_email: true, enable_push: true, enable_sms: false })
    expect(document.accountInvitation).toEqual({})
  })

  test('default document includes every catalog field', async () => {
    const document = await buildDefaultNotificationTemplateDocument()
    expect(Object.keys(document).sort()).toEqual(
      ['defaultLocale', 'invitationSmsEnabled', ...Object.values(NOTIFICATION_TEMPLATE_FIELDS)].sort(),
    )
  })
})
