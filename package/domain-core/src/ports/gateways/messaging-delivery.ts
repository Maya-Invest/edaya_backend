import type { AccountInvitationKind } from '../../domain'

export type SubmissionResult
  = | { status: 'accepted', providerMessageId?: string }
    | { status: 'rejected', reason: string, retryable: boolean }
    | { status: 'uncertain' }

export type PhoneMethod = 'sms' | 'whatsapp'
export type DeliveryLocale = 'fr' | 'en'

export interface InvitationMessage {
  attemptId: string
  invitationId: string
  destination: string
  locale: DeliveryLocale
  schoolName: string
  inviteeName: string
  actorKind: AccountInvitationKind
  invitationToken: string
  inviteUrl: string
  expiresAt: string
  subject: string
  body: string
}

export interface BusinessMessage {
  attemptId: string
  deliveryId: string
  plainText?: string
  correlation?: { deliveryId: string, subjectId: string, schoolId: string }
  destination: string
  locale: DeliveryLocale
  eventKey: string
  variables: Readonly<Record<string, string>>
  subject: string
  body: string
}

export interface InvitationEmailPort {
  sendInvitationEmail: (message: InvitationMessage) => Promise<SubmissionResult>
  /** Formats the message exactly as `sendInvitationEmail` would, without sending it. */
  previewInvitationEmail?: (message: InvitationMessage) => Promise<import('./notification-messaging').AdapterPreview>
}
export interface InvitationPhonePort {
  supports: (phone: string) => boolean
  sendInvitationPhone: (message: InvitationMessage) => Promise<SubmissionResult>
  previewInvitationPhone?: (message: InvitationMessage) => Promise<import('./notification-messaging').AdapterPreview>
  /** WhatsApp only: the approved template variants this adapter maps to. */
  templateVariants?: () => readonly import('./notification-messaging').WhatsAppTemplateVariant[]
}
export interface BusinessEmailPort {
  sendBusinessEmail: (message: BusinessMessage) => Promise<SubmissionResult>
  previewBusinessEmail?: (message: BusinessMessage) => Promise<import('./notification-messaging').AdapterPreview>
}
export interface BusinessPhonePort {
  supports: (phone: string) => boolean
  sendBusinessPhone: (message: BusinessMessage) => Promise<SubmissionResult>
  previewBusinessPhone?: (message: BusinessMessage) => Promise<import('./notification-messaging').AdapterPreview>
  templateVariants?: () => readonly import('./notification-messaging').WhatsAppTemplateVariant[]
}
export interface BusinessPushPort {
  sendBusinessPush: (message: BusinessMessage) => Promise<SubmissionResult>
  previewBusinessPush?: (message: BusinessMessage) => Promise<import('./notification-messaging').AdapterPreview>
}

export interface SchoolDeliveryAdapters {
  invitationPhone: Partial<Record<PhoneMethod, InvitationPhonePort>>
  businessPhone: Partial<Record<PhoneMethod, BusinessPhonePort>>
  invitationEmail?: InvitationEmailPort
  businessEmail?: BusinessEmailPort
  businessPush?: BusinessPushPort
}
