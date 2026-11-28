import type { EventNotificationTemplateKey, NotificationTemplateKey } from './notification-template-keys'
import { z } from 'zod'
import {
  ACCOUNT_INVITATION_TEMPLATE_KEY,
  EVENT_NOTIFICATION_TEMPLATE_KEYS,
  NOTIFICATION_TEMPLATE_FIELDS,
} from './notification-template-keys'

const phoneMethods = z.array(z.enum(['sms', 'whatsapp'])).max(2).refine(methods => new Set(methods).size === methods.length)
const phoneDeliveryPolicySchema = z.object({
  allowed: phoneMethods,
  default: z.enum(['sms', 'whatsapp']).nullable(),
}).refine(policy => policy.default === null ? policy.allowed.length === 0 : policy.allowed.includes(policy.default))
export const schoolPhonePolicySchema = z.object({ business: phoneDeliveryPolicySchema, invitation: phoneDeliveryPolicySchema })
export type SchoolPhonePolicy = z.infer<typeof schoolPhonePolicySchema>

/**
 * Per-event channel switches. Wording is owned by `@edaya/notification-templates`; any legacy copy
 * keys still present on a stored row are stripped when it is parsed.
 */
export const eventNotificationTemplateEntrySchema = z.object({
  enable_email: z.boolean().default(true),
  enable_push: z.boolean().default(true),
  enable_sms: z.boolean().default(false),
})

/** Invitations have no per-event switches; phone delivery is governed by `phonePolicy.invitation`. */
export const invitationNotificationTemplateEntrySchema = z.object({})

export const notificationLocaleSchema = z.enum(['fr', 'en'])

export type EventNotificationTemplateEntry = z.infer<typeof eventNotificationTemplateEntrySchema>
export type InvitationNotificationTemplateEntry = z.infer<typeof invitationNotificationTemplateEntrySchema>

export const schoolNotificationTemplateCatalogSchema = z.object({
  phonePolicy: schoolPhonePolicySchema.optional(),
  invitationSmsEnabled: z.boolean().default(false),
  /** Language used for recipients without an account choice, and for invitations. */
  defaultLocale: notificationLocaleSchema.default('fr'),
  announcementPublished: eventNotificationTemplateEntrySchema.default({}),
  reportCardPublished: eventNotificationTemplateEntrySchema.default({}),
  attendanceRecorded: eventNotificationTemplateEntrySchema.default({}),
  assessmentResultRecorded: eventNotificationTemplateEntrySchema.default({}),
  incidentRecorded: eventNotificationTemplateEntrySchema.default({}),
  assessmentDueSoon: eventNotificationTemplateEntrySchema.default({}),
  calendarEventReminder: eventNotificationTemplateEntrySchema.default({}),
  studentPhotoApproved: eventNotificationTemplateEntrySchema.default({}),
  studentPhotoRejected: eventNotificationTemplateEntrySchema.default({}),
  familyFeedbackOpened: eventNotificationTemplateEntrySchema.default({}),
  familyFeedbackReminder: eventNotificationTemplateEntrySchema.default({}),
  familyFeedbackPublished: eventNotificationTemplateEntrySchema.default({}),
  familyFeedbackPurgeReminder: eventNotificationTemplateEntrySchema.default({}),
  accountInvitation: invitationNotificationTemplateEntrySchema.default({}),
})

export type SchoolNotificationTemplateCatalog = z.infer<typeof schoolNotificationTemplateCatalogSchema>
export type SchoolNotificationTemplateCatalogInput = z.input<typeof schoolNotificationTemplateCatalogSchema>

/** @deprecated Use SchoolNotificationTemplateCatalog. Kept as an alias for merge/defaults call sites. */
export const schoolNotificationTemplateDocumentSchema = schoolNotificationTemplateCatalogSchema
export type SchoolNotificationTemplateDocument = SchoolNotificationTemplateCatalog

export function notificationTemplateField(
  key: NotificationTemplateKey,
): typeof NOTIFICATION_TEMPLATE_FIELDS[NotificationTemplateKey] {
  return NOTIFICATION_TEMPLATE_FIELDS[key]
}

export function readEventNotificationTemplate(
  catalog: SchoolNotificationTemplateCatalog,
  key: EventNotificationTemplateKey,
): EventNotificationTemplateEntry {
  return catalog[NOTIFICATION_TEMPLATE_FIELDS[key]] as EventNotificationTemplateEntry
}

export function readInvitationNotificationTemplate(
  catalog: SchoolNotificationTemplateCatalog,
): InvitationNotificationTemplateEntry {
  return catalog[NOTIFICATION_TEMPLATE_FIELDS[ACCOUNT_INVITATION_TEMPLATE_KEY]]
}

export function isEventNotificationTemplateKey(
  key: string,
): key is EventNotificationTemplateKey {
  return (EVENT_NOTIFICATION_TEMPLATE_KEYS as readonly string[]).includes(key)
}
