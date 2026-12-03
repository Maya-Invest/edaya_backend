import type { WhatsAppTemplateRecord } from '@edaya/core'
import type { BusinessTemplates } from '../src'
import { AccountInvitationKind, EVENT_NOTIFICATION_TEMPLATE_KEYS, NOTIFICATION_TEMPLATE_VARIABLES } from '@edaya/core'
import { expect, test } from 'bun:test'
import { normalizeTemplateStatus, WhatsAppBusinessPhone, WhatsAppClient, WhatsAppInvitationPhone } from '../src'

const templates = Object.fromEntries(EVENT_NOTIFICATION_TEMPLATE_KEYS.map(key => [key, Object.fromEntries((['en', 'fr'] as const).map(language => [language, { name: key.replaceAll('.', '_'), language, parameters: [...NOTIFICATION_TEMPLATE_VARIABLES[key]].slice(0, 2) }]))])) as unknown as BusinessTemplates
const invitationTemplates = {
  en: { name: 'invite', language: 'en', parameters: ['inviteeName', 'schoolName', 'expiresAt'], buttonBaseUrl: 'https://app.example/invite/' },
  fr: { name: 'invite', language: 'fr', parameters: ['inviteeName', 'schoolName', 'expiresAt'], buttonBaseUrl: 'https://app.example/invite/' },
}
const message = { destination: '+2250712345678', attemptId: 'school:attempt', deliveryId: 'd', locale: 'fr' as const, eventKey: 'report_card.published', subject: '', body: '', variables: { schoolName: 'Lycée', studentName: 'Awa' } }

function client(sent: unknown[]) {
  return new WhatsAppClient({ token: 't', phoneId: 'p', version: 'v1' }, async (_url, init) => {
    sent.push(init.body)
    return Response.json({ messages: [{ id: 'external' }] })
  })
}

test('variants Meta reports as not approved are neither sent nor previewed; unknown variants still send', async () => {
  const sent: unknown[] = []
  const statuses = new Map<string, WhatsAppTemplateRecord>([
    ['report_card_published\0fr', { name: 'report_card_published', language: 'fr', status: 'paused' }],
    ['report_card_published\0en', { name: 'report_card_published', language: 'en', status: 'approved', bodyText: '{{1}}: {{2}}\'s report card is ready.' }],
  ])
  const business = new WhatsAppBusinessPhone(client(sent), templates, async (name, language) => statuses.get(`${name}\0${language}`))

  expect(await business.sendBusinessPhone(message)).toEqual({ status: 'rejected', reason: 'WHATSAPP_TEMPLATE_PAUSED', retryable: false })
  expect(await business.previewBusinessPhone(message)).toEqual({ available: false, reason: 'WHATSAPP_TEMPLATE_PAUSED' })
  expect(sent).toHaveLength(0)

  const english = { ...message, locale: 'en' as const }
  expect(await business.previewBusinessPhone(english)).toEqual({ available: true, content: {
    text: 'Lycée: Awa\'s report card is ready.',
    whatsapp: { templateName: 'report_card_published', language: 'en', parameters: ['Lycée', 'Awa'], status: 'approved' },
  } })
  expect((await business.sendBusinessPhone(english)).status).toBe('accepted')

  const unknown = { ...message, eventKey: 'attendance.recorded', variables: { schoolName: 'Lycée', studentName: 'Awa' } }
  expect((await business.sendBusinessPhone(unknown)).status).toBe('accepted')
  expect(await business.previewBusinessPhone(unknown)).toMatchObject({ available: true, content: { whatsapp: { status: 'unknown' } } })
  expect(sent).toHaveLength(2)
})

test('invitation previews use the same parameters and button as the send', async () => {
  const sent: string[] = []
  const invitation = new WhatsAppInvitationPhone(client(sent as unknown[]), invitationTemplates, async () => ({ name: 'invite', language: 'en', status: 'approved', bodyText: '{{1}}, join {{2}} before {{3}}.', buttonText: 'Accept' }))
  const input = { ...message, locale: 'en' as const, invitationId: 'i', schoolName: 'School', inviteeName: 'Recipient', actorKind: AccountInvitationKind.Guardian, invitationToken: 'token', inviteUrl: 'https://app.example/invite/guardian/token', expiresAt: 'tomorrow' }

  expect(await invitation.previewInvitationPhone(input)).toEqual({ available: true, content: {
    text: 'Recipient, join School before tomorrow.',
    buttons: [{ label: 'Accept', url: 'https://app.example/invite/guardian/token' }],
    whatsapp: { templateName: 'invite', language: 'en', parameters: ['Recipient', 'School', 'tomorrow'], status: 'approved' },
  } })
  await invitation.sendInvitationPhone(input)
  expect(JSON.parse(sent[0]!).template.components[1].parameters[0].text).toBe('guardian/token')
})

test('adapters list every mapped variant', () => {
  const business = new WhatsAppBusinessPhone(client([]), templates)
  expect(business.templateVariants()).toHaveLength(EVENT_NOTIFICATION_TEMPLATE_KEYS.length * 2)
  // A single per-language mapping is used for both audiences.
  expect(new WhatsAppInvitationPhone(client([]), invitationTemplates).templateVariants()).toEqual((['family', 'staff'] as const).flatMap(audience => [
    { purpose: 'invitation', key: 'account_invitation', audience, locale: 'fr', name: 'invite', language: 'fr' },
    { purpose: 'invitation', key: 'account_invitation', audience, locale: 'en', name: 'invite', language: 'en' },
  ]))
})

test('the template catalog is read across pages with status and approved text', async () => {
  const urls: string[] = []
  const pages = [
    { data: [{ name: 'invite', language: 'fr', status: 'APPROVED', components: [{ type: 'BODY', text: '{{1}}, rejoignez {{2}}' }, { type: 'BUTTONS', buttons: [{ type: 'URL', text: 'Accepter' }] }] }], paging: { next: 'https://graph.example/next' } },
    { data: [{ name: 'invite', language: 'en', status: 'PAUSED' }, { name: 'legacy', language: 'en', status: 'SOMETHING_NEW' }] },
  ]
  const listing = new WhatsAppClient({ token: 't', phoneId: 'p', version: 'v20.0' }, async (url) => {
    urls.push(url)
    return Response.json(pages.shift())
  })

  expect(await listing.listTemplates('waba')).toEqual([
    { name: 'invite', language: 'fr', status: 'approved', bodyText: '{{1}}, rejoignez {{2}}', buttonText: 'Accepter' },
    { name: 'invite', language: 'en', status: 'paused' },
    { name: 'legacy', language: 'en', status: 'unknown' },
  ])
  expect(urls).toEqual(['https://graph.facebook.com/v20.0/waba/message_templates?fields=name,language,status,components&limit=100', 'https://graph.example/next'])
  expect(['APPROVED', 'PAUSED', 'FLAGGED', 'REJECTED', 'DISABLED', 'PENDING', undefined].map(normalizeTemplateStatus)).toEqual(['approved', 'paused', 'paused', 'rejected', 'disabled', 'pending', 'unknown'])
})

/** Mirrors the approved Meta templates: two body values and an /account_linking/{{1}} button. */
const audienceTemplates = {
  family: {
    fr: { name: 'account_family_invitation_fr', language: 'en', parameters: ['inviteeName', 'schoolName'], buttonBaseUrl: 'https://app.edayaplus.com/account_linking/' },
    en: { name: 'account_family_invitation_en', language: 'en', parameters: ['inviteeName', 'schoolName'], buttonBaseUrl: 'https://app.edayaplus.com/account_linking/' },
  },
  staff: {
    fr: { name: 'account_staff_invitation_fr', language: 'fr', parameters: ['inviteeName', 'schoolName'], buttonBaseUrl: 'https://app.edayaplus.com/account_linking/' },
    en: { name: 'account_staff_invitation_en', language: 'en', parameters: ['inviteeName', 'schoolName'], buttonBaseUrl: 'https://app.edayaplus.com/account_linking/' },
  },
}

test('guardians get the family template and staff and teachers the staff template, with role/token in the button', async () => {
  const sent: string[] = []
  const invitation = new WhatsAppInvitationPhone(client(sent as unknown[]), audienceTemplates)
  const base = { ...message, invitationId: 'i', schoolName: 'Lycée', inviteeName: 'Awa', invitationToken: 'tok/en', inviteUrl: '', expiresAt: '12 déc.' }
  const cases = [
    [AccountInvitationKind.Guardian, 'fr', 'account_family_invitation_fr', 'en'],
    [AccountInvitationKind.Guardian, 'en', 'account_family_invitation_en', 'en'],
    [AccountInvitationKind.Teacher, 'fr', 'account_staff_invitation_fr', 'fr'],
    [AccountInvitationKind.Staff, 'en', 'account_staff_invitation_en', 'en'],
  ] as const
  for (const [actorKind, locale, name, language] of cases) {
    expect((await invitation.sendInvitationPhone({ ...base, actorKind, locale })).status).toBe('accepted')
    const { template } = JSON.parse(sent.at(-1)!)
    expect(template.name).toBe(name)
    expect(template.language.code).toBe(language)
    expect(template.components).toEqual([
      { type: 'body', parameters: [{ type: 'text', text: 'Awa' }, { type: 'text', text: 'Lycée' }] },
      { type: 'button', sub_type: 'url', index: '0', parameters: [{ type: 'text', text: `${actorKind}/tok%2Fen` }] },
    ])
  }
  expect(await invitation.previewInvitationPhone({ ...base, actorKind: AccountInvitationKind.Teacher, locale: 'fr' })).toMatchObject({
    available: true,
    content: { buttons: [{ url: 'https://app.edayaplus.com/account_linking/teacher/tok%2Fen' }], whatsapp: { templateName: 'account_staff_invitation_fr', parameters: ['Awa', 'Lycée'] } },
  })
})

/** Mirrors the approved single Meta template: name, school and workspace label, and an /account_linking/{{1}} button. */
const singleTemplates = {
  fr: { name: 'account_prod_invitation', language: 'fr', parameters: ['inviteeName', 'schoolName', 'workspaceLabel'], buttonBaseUrl: 'https://app.edayaplus.com/account_linking/' },
  en: { name: 'account_prod_invitation', language: 'en', parameters: ['inviteeName', 'schoolName', 'workspaceLabel'], buttonBaseUrl: 'https://app.edayaplus.com/account_linking/' },
}

test('one template per language fills the workspace label from the invitee role', async () => {
  const sent: string[] = []
  const invitation = new WhatsAppInvitationPhone(client(sent as unknown[]), singleTemplates)
  const base = { ...message, invitationId: 'i', schoolName: 'Lycée', inviteeName: 'Awa', invitationToken: 'tok', inviteUrl: '', expiresAt: '12 déc.' }
  const cases = [
    [AccountInvitationKind.Guardian, 'fr', 'Famille'],
    [AccountInvitationKind.Guardian, 'en', 'Family'],
    [AccountInvitationKind.Teacher, 'fr', 'de travail'],
    [AccountInvitationKind.Staff, 'en', 'work space'],
  ] as const
  for (const [actorKind, locale, label] of cases) {
    expect((await invitation.sendInvitationPhone({ ...base, actorKind, locale })).status).toBe('accepted')
    const { template } = JSON.parse(sent.at(-1)!)
    expect(template.name).toBe('account_prod_invitation')
    expect(template.language.code).toBe(locale)
    expect(template.components).toEqual([
      { type: 'body', parameters: ['Awa', 'Lycée', label].map(text => ({ type: 'text', text })) },
      { type: 'button', sub_type: 'url', index: '0', parameters: [{ type: 'text', text: `${actorKind}/tok` }] },
    ])
  }
  expect(await invitation.previewInvitationPhone({ ...base, actorKind: AccountInvitationKind.Guardian, locale: 'fr' })).toMatchObject({
    available: true,
    content: { buttons: [{ url: 'https://app.edayaplus.com/account_linking/guardian/tok' }], whatsapp: { templateName: 'account_prod_invitation', language: 'fr', parameters: ['Awa', 'Lycée', 'Famille'] } },
  })
})

test('invitation templates must use the approved value order and an invite or account_linking button', () => {
  const bad = (change: Record<string, unknown>) => () => new WhatsAppInvitationPhone(client([]), { ...audienceTemplates, staff: { ...audienceTemplates.staff, fr: { ...audienceTemplates.staff.fr, ...change } } })
  expect(bad({ parameters: ['schoolName', 'inviteeName'] })).toThrow()
  expect(bad({ parameters: [] })).toThrow()
  expect(bad({ buttonBaseUrl: 'https://app.edayaplus.com/other/' })).toThrow()
  expect(bad({ buttonBaseUrl: 'http://app.edayaplus.com/account_linking/' })).toThrow()
  expect(bad({ parameters: ['inviteeName', 'workspaceLabel'] })).toThrow()
  expect(bad({ parameters: ['inviteeName', 'schoolName', 'workspaceLabel', 'expiresAt'] })).toThrow()
  expect(bad({ parameters: ['inviteeName', 'schoolName', 'inviteUrl'] })).toThrow()
  expect(bad({ parameters: ['inviteeName', 'schoolName', 'expiresAt'] })).not.toThrow()
  expect(bad({ parameters: ['inviteeName', 'schoolName', 'workspaceLabel'] })).not.toThrow()
})
