import type { OtpMessage, OtpPhonePort } from '@edaya/account'
import type { AdapterPreview, BusinessMessage, BusinessPhonePort, DeliveryLocale, EventNotificationTemplateKey, InvitationMessage, InvitationPhonePort, SubmissionResult, WhatsAppTemplateRecord, WhatsAppTemplateStatus, WhatsAppTemplateStatusLookup, WhatsAppTemplateVariant } from '@edaya/core'
import { EVENT_NOTIFICATION_TEMPLATE_KEYS, NOTIFICATION_TEMPLATE_VARIABLES } from '@edaya/core'

export interface Template { name: string, language: string }
export type LocalizedTemplate = Record<DeliveryLocale, Template>
export interface SchoolTemplate extends Template { parameters: readonly string[], buttonBaseUrl?: string }
export type BusinessTemplates = Record<EventNotificationTemplateKey, Record<DeliveryLocale, SchoolTemplate>>
/** Who an invitation is for: guardians get the family templates; staff and teachers the staff templates. */
export type InvitationAudience = 'family' | 'staff'
/** One template per language, or one per audience and language. */
export type InvitationTemplates = Record<DeliveryLocale, SchoolTemplate> | Record<InvitationAudience, Record<DeliveryLocale, SchoolTemplate>>
type InvitationTemplatesByAudience = Record<InvitationAudience, Record<DeliveryLocale, SchoolTemplate>>

export function invitationAudience(actorKind: string): InvitationAudience {
  return actorKind === 'guardian' ? 'family' : 'staff'
}

function byAudience(templates: InvitationTemplates): InvitationTemplatesByAudience {
  return 'family' in templates || 'staff' in templates
    ? templates as InvitationTemplatesByAudience
    : { family: templates as Record<DeliveryLocale, SchoolTemplate>, staff: templates as Record<DeliveryLocale, SchoolTemplate> }
}

/** `workspaceLabel` fills the approved copy "your EDaya {{3}} account" / "votre espace {{3}} EDaya". */
export const INVITATION_WORKSPACE_LABELS: Record<InvitationAudience, Record<DeliveryLocale, string>> = {
  family: { fr: 'Famille', en: 'Family' },
  staff: { fr: 'de travail', en: 'work space' },
}

/** Invitation bodies start with inviteeName, schoolName; an optional third value is the expiry date or the workspace label. */
function validInvitationParameters(parameters: readonly string[]): boolean {
  return parameters.length > 0 && parameters.length <= 3 && parameters.every((parameter, index) =>
    index < 2 ? parameter === ['inviteeName', 'schoolName'][index] : parameter === 'expiresAt' || parameter === 'workspaceLabel')
}
export interface WhatsAppConnection { token: string, phoneId: string, version: string }
interface Component { type: 'body' | 'button', sub_type?: 'url', index?: '0', parameters: { type: 'text', text: string }[] }

export function validateSchoolTemplates(catalog: Record<string, Record<DeliveryLocale, SchoolTemplate>>, purpose: 'business' | 'invitation'): void {
  for (const key of purpose === 'business' ? EVENT_NOTIFICATION_TEMPLATE_KEYS : ['account_invitation'] as const) {
    for (const locale of ['fr', 'en'] as const) {
      const template = catalog[key]?.[locale]
      const allowed: readonly string[] = NOTIFICATION_TEMPLATE_VARIABLES[key]
      if (!template || !/^[a-z0-9_]+$/.test(template.name) || !/^[a-z]{2}(?:_[A-Z]{2})?$/.test(template.language) || !Array.isArray(template.parameters) || (purpose === 'business' && !template.parameters.every(parameter => allowed.includes(parameter))))
        throw new Error(`Invalid WhatsApp template ${key}/${locale}`)
      if (purpose === 'business' && template.buttonBaseUrl !== undefined)
        throw new Error(`Invalid WhatsApp business parameters for ${key}/${locale}`)
      // The invitation URL button carries "{role}/{token}".
      if (purpose === 'invitation' && (!validInvitationParameters(template.parameters) || typeof template.buttonBaseUrl !== 'string' || !/^https:\/\/[^/]+\/(?:invite|account_linking)\/$/.test(template.buttonBaseUrl)))
        throw new Error(`Invalid WhatsApp invitation parameters for ${key}/${locale}`)
    }
  }
}

const text = (value: string): Component['parameters'][number] => ({ type: 'text' as const, text: value })
function body(parameters: readonly string[], values: Readonly<Record<string, string>>): Component[] | undefined {
  if (parameters.some(key => typeof values[key] !== 'string' || !values[key].trim()))
    return undefined
  return parameters.length ? [{ type: 'body', parameters: parameters.map(key => text(values[key]!)) }] : []
}
const button = (value: string): Component => ({ type: 'button', sub_type: 'url', index: '0', parameters: [text(value)] })

/** Meta template review states, normalized; an unlisted value is `unknown`. */
export function normalizeTemplateStatus(value: string | undefined): WhatsAppTemplateStatus {
  const status = value?.toUpperCase()
  if (status === 'APPROVED')
    return 'approved'
  if (status === 'PENDING' || status === 'IN_APPEAL')
    return 'pending'
  if (status === 'PAUSED' || status === 'FLAGGED' || status === 'LIMIT_EXCEEDED')
    return 'paused'
  if (status === 'REJECTED')
    return 'rejected'
  if (status === 'DISABLED' || status === 'DELETED' || status === 'PENDING_DELETION')
    return 'disabled'
  return 'unknown'
}

/** Approved body with `{{1}}`-style placeholders replaced by the ordered parameter values. */
function fillApprovedText(template: WhatsAppTemplateRecord | undefined, values: readonly string[]): string | undefined {
  return template?.bodyText?.replace(/\{\{(\d+)\}\}/g, (match, index: string) => values[Number(index) - 1] ?? match)
}

/**
 * Shared by sending and previews. A variant Meta reports as not approved is unavailable; a variant
 * with no known status yet is still sent, so delivery keeps working before the first catalog refresh.
 */
async function approval(lookup: WhatsAppTemplateStatusLookup | undefined, template: Template): Promise<{ record?: WhatsAppTemplateRecord, blocked?: string }> {
  const record = await lookup?.(template.name, template.language)
  return record && record.status !== 'approved' ? { record, blocked: `WHATSAPP_TEMPLATE_${record.status.toUpperCase()}` } : { record }
}

function preview(template: Template, record: WhatsAppTemplateRecord | undefined, parameters: readonly string[], buttonUrl?: string): AdapterPreview {
  return { available: true, content: {
    text: fillApprovedText(record, parameters),
    ...(buttonUrl ? { buttons: [{ label: record?.buttonText, url: buttonUrl }] } : {}),
    whatsapp: { templateName: template.name, language: template.language, parameters, status: record?.status ?? 'unknown' },
  } }
}

export class WhatsAppClient {
  constructor(private readonly connection: WhatsAppConnection, private readonly request: (url: string, init: RequestInit) => Promise<Response> = fetch) {}
  async submit(to: string, reference: string, template: Template, components: Component[]): Promise<SubmissionResult> {
    const { token, phoneId, version } = this.connection
    try {
      const response = await this.request(`https://graph.facebook.com/${version}/${phoneId}/messages`, {
        method: 'POST',
        signal: AbortSignal.timeout(10000),
        headers: { 'authorization': `Bearer ${token}`, 'content-type': 'application/json' },
        body: JSON.stringify({ messaging_product: 'whatsapp', to: to.slice(1), type: 'template', biz_opaque_callback_data: reference, template: { name: template.name, language: { code: template.language }, components } }),
      })
      if (!response.ok)
        return response.status >= 500 ? { status: 'uncertain' } : { status: 'rejected', reason: 'WHATSAPP_REJECTED', retryable: false }
      const payload = await response.json() as { messages?: { id?: string }[] }
      const id = payload.messages?.[0]?.id
      return typeof id === 'string' && id.trim() ? { status: 'accepted', providerMessageId: id } : { status: 'uncertain' }
    }
    catch { return { status: 'uncertain' } }
  }

  /** Every template in the business account with its Meta status and approved text. */
  async listTemplates(businessAccountId: string): Promise<WhatsAppTemplateRecord[]> {
    const { token, version } = this.connection
    const templates: WhatsAppTemplateRecord[] = []
    let next: string | undefined = `https://graph.facebook.com/${version}/${businessAccountId}/message_templates?fields=name,language,status,components&limit=100`
    while (next) {
      const response = await this.request(next, { headers: { authorization: `Bearer ${token}` }, signal: AbortSignal.timeout(10000) })
      if (!response.ok)
        throw new Error(`WHATSAPP_TEMPLATE_LIST_FAILED_${response.status}`)
      const page = await response.json() as { data?: { name?: string, language?: string, status?: string, components?: { type?: string, text?: string, buttons?: { type?: string, text?: string }[] }[] }[], paging?: { next?: string } }
      for (const item of page.data ?? []) {
        if (!item.name || !item.language)
          continue
        const bodyText = item.components?.find(component => component.type === 'BODY')?.text
        const buttonText = item.components?.find(component => component.type === 'BUTTONS')?.buttons?.find(entry => entry.type === 'URL')?.text
        templates.push({ name: item.name, language: item.language, status: normalizeTemplateStatus(item.status), ...(bodyText ? { bodyText } : {}), ...(buttonText ? { buttonText } : {}) })
      }
      next = page.paging?.next
    }
    return templates
  }
}
class WhatsAppPhone {
  constructor(protected readonly client: WhatsAppClient) {}
  supports(phone: string): boolean { return /^\+[1-9]\d{6,14}$/.test(phone) }
}
export class WhatsAppOtpPhone extends WhatsAppPhone implements OtpPhonePort {
  constructor(client: WhatsAppClient, private readonly templates: LocalizedTemplate) { super(client) }
  sendOtpPhone(message: OtpMessage): Promise<SubmissionResult> {
    return this.client.submit(message.destination, message.attemptId, this.templates[message.locale], [{ type: 'body', parameters: [text(message.code)] }, button(message.code)])
  }
}
export class WhatsAppInvitationPhone extends WhatsAppPhone implements InvitationPhonePort {
  private readonly templates: InvitationTemplatesByAudience
  constructor(client: WhatsAppClient, templates: InvitationTemplates, private readonly status?: WhatsAppTemplateStatusLookup) {
    super(client)
    this.templates = byAudience(templates)
    for (const audience of ['family', 'staff'] as const)
      validateSchoolTemplates({ account_invitation: this.templates[audience] }, 'invitation')
  }

  private format(message: InvitationMessage): { template: SchoolTemplate, components: Component[] | undefined, parameters: string[], buttonUrl: string } {
    const audience = invitationAudience(message.actorKind)
    const template = this.templates[audience][message.locale]
    const values: Record<string, unknown> = { ...message, workspaceLabel: INVITATION_WORKSPACE_LABELS[audience][message.locale] }
    const components = body(template.parameters, values as Record<string, string>)
    const buttonPath = `${message.actorKind}/${encodeURIComponent(message.invitationToken)}`
    return { template, components: components && message.invitationToken.trim() ? [...components, button(buttonPath)] : undefined, parameters: template.parameters.map(key => String(values[key] ?? '')), buttonUrl: `${template.buttonBaseUrl ?? ''}${buttonPath}` }
  }

  async sendInvitationPhone(message: InvitationMessage): Promise<SubmissionResult> {
    const { template, components } = this.format(message)
    if (!components)
      return { status: 'rejected', reason: 'WHATSAPP_TEMPLATE_VARIABLE_MISSING', retryable: false }
    const { blocked } = await approval(this.status, template)
    if (blocked)
      return { status: 'rejected', reason: blocked, retryable: false }
    return this.client.submit(message.destination, message.attemptId, template, components)
  }

  async previewInvitationPhone(message: InvitationMessage): Promise<AdapterPreview> {
    const { template, components, parameters, buttonUrl } = this.format(message)
    if (!components)
      return { available: false, reason: 'WHATSAPP_TEMPLATE_VARIABLE_MISSING' }
    const { record, blocked } = await approval(this.status, template)
    return blocked ? { available: false, reason: blocked } : preview(template, record, parameters, buttonUrl)
  }

  templateVariants(): WhatsAppTemplateVariant[] {
    return (['family', 'staff'] as const).flatMap(audience => (['fr', 'en'] as const).map(locale => ({ purpose: 'invitation' as const, key: 'account_invitation', audience, locale, name: this.templates[audience][locale].name, language: this.templates[audience][locale].language })))
  }
}
export class WhatsAppBusinessPhone extends WhatsAppPhone implements BusinessPhonePort {
  constructor(client: WhatsAppClient, private readonly templates: BusinessTemplates, private readonly status?: WhatsAppTemplateStatusLookup) {
    super(client)
    validateSchoolTemplates(templates, 'business')
  }

  private format(message: BusinessMessage): { template: SchoolTemplate, components: Component[], parameters: string[] } | undefined {
    const event = EVENT_NOTIFICATION_TEMPLATE_KEYS.find(key => key === message.eventKey)
    const template = event && this.templates[event][message.locale]
    const components = template && body(template.parameters, message.variables)
    return template && components ? { template, components, parameters: template.parameters.map(key => message.variables[key] ?? '') } : undefined
  }

  async sendBusinessPhone(message: BusinessMessage): Promise<SubmissionResult> {
    const formatted = this.format(message)
    if (!formatted)
      return { status: 'rejected', reason: 'WHATSAPP_TEMPLATE_UNAVAILABLE', retryable: false }
    const { blocked } = await approval(this.status, formatted.template)
    if (blocked)
      return { status: 'rejected', reason: blocked, retryable: false }
    return this.client.submit(message.destination, message.attemptId, formatted.template, formatted.components)
  }

  async previewBusinessPhone(message: BusinessMessage): Promise<AdapterPreview> {
    const formatted = this.format(message)
    if (!formatted)
      return { available: false, reason: 'WHATSAPP_TEMPLATE_UNAVAILABLE' }
    const { record, blocked } = await approval(this.status, formatted.template)
    return blocked ? { available: false, reason: blocked } : preview(formatted.template, record, formatted.parameters)
  }

  templateVariants(): WhatsAppTemplateVariant[] {
    return EVENT_NOTIFICATION_TEMPLATE_KEYS.flatMap(key => (['fr', 'en'] as const).map(locale => ({ purpose: 'business' as const, key, locale, name: this.templates[key][locale].name, language: this.templates[key][locale].language })))
  }
}
