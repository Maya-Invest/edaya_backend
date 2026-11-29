import type { BusinessMessage, DeliveryLocale, InvitationMessage, PhoneMethod } from './messaging-delivery'

export type NotificationPurpose = 'business' | 'invitation'
export type NotificationAdapterChannel = 'email' | 'push' | PhoneMethod
export type NotificationPreviewChannel = 'inbox' | NotificationAdapterChannel

/** Meta template review status, normalized. `unknown` means EDaya has not received a status yet. */
export type WhatsAppTemplateStatus = 'approved' | 'pending' | 'paused' | 'rejected' | 'disabled' | 'unknown'

export interface WhatsAppTemplateRecord {
  name: string
  language: string
  status: WhatsAppTemplateStatus
  /** Approved body text with `{{1}}`-style placeholders, when known from Meta. */
  bodyText?: string
  /** Approved URL button label, when known from Meta. */
  buttonText?: string
}

/** Reads the latest known Meta status for one template variant. */
export type WhatsAppTemplateStatusLookup = (name: string, language: string) => Promise<WhatsAppTemplateRecord | undefined>

export interface WhatsAppTemplateVariant {
  purpose: NotificationPurpose
  key: string
  /** Invitations only: family (guardians) or staff (staff and teachers) templates. */
  audience?: 'family' | 'staff'
  locale: DeliveryLocale
  name: string
  language: string
}

/** What a channel adapter would send, without sending it. */
export interface ChannelPreviewContent {
  subject?: string
  title?: string
  html?: string
  text?: string
  buttons?: ReadonlyArray<{ label?: string, url?: string }>
  sms?: { encoding: 'gsm7' | 'ucs2', length: number, segments: number }
  whatsapp?: { templateName: string, language: string, parameters: readonly string[], status: WhatsAppTemplateStatus }
}

export type AdapterPreview
  = | { available: true, content: ChannelPreviewContent }
    | { available: false, reason: string }

export interface AdapterAvailability {
  purpose: NotificationPurpose
  channel: NotificationAdapterChannel
  /** Composed and enabled in this environment. */
  configured: boolean
  healthy: boolean
  reason?: string
  /** Definitive provider rejections in the last 24 hours. */
  recentRejections: number
}

export interface WhatsAppVariantAvailability extends WhatsAppTemplateVariant {
  status: WhatsAppTemplateStatus
}

export interface NotificationAvailability {
  adapters: AdapterAvailability[]
  whatsappVariants: WhatsAppVariantAvailability[]
}

export type NotificationPreviewRequest
  = | { purpose: 'business', channel: NotificationAdapterChannel, message: BusinessMessage }
    | { purpose: 'invitation', channel: Exclude<NotificationAdapterChannel, 'push'>, message: InvitationMessage }

/** Availability and previews from the same adapters that send. */
export interface NotificationMessagingPort {
  availability: () => Promise<NotificationAvailability>
  preview: (request: NotificationPreviewRequest) => Promise<AdapterPreview>
}
