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

export const baseMessageTemplateSchema = z.object({
  title: z.string().min(1, 'title must not be blank'),
  body: z.string().min(1, 'body must not be blank'),
})

export const richMessageTemplateSchema = z.object({
  subject: z.string().min(1, 'subject must not be blank'),
  body: z.string().min(1, 'body must not be blank'),
})

export const simpleMessageTemplateSchema = z.object({
  body: z.string().min(1, 'body must not be blank'),
})

export const eventNotificationTemplateEntrySchema = z.object({
  enable_email: z.boolean().default(true),
  enable_push: z.boolean().default(true),
  enable_sms: z.boolean().default(false),
  base_message: baseMessageTemplateSchema,
  rich_message: richMessageTemplateSchema,
  simple_message: simpleMessageTemplateSchema,
})

const invitationCopy = z.string().min(1).refine(
  text => !/<a(?:\s|>)|https?:\/\//i.test(text),
  'Invitation messages must not contain raw links or HTML anchors; use {{inviteUrl}} or let EDaya append the invitation link.',
)

export const invitationNotificationTemplateEntrySchema = z.object({
  rich_message: z.object({ subject: invitationCopy, body: invitationCopy }),
  simple_message: z.object({ body: invitationCopy }),
})

export type BaseMessageTemplate = z.infer<typeof baseMessageTemplateSchema>
export type RichMessageTemplate = z.infer<typeof richMessageTemplateSchema>
export type SimpleMessageTemplate = z.infer<typeof simpleMessageTemplateSchema>
export type EventNotificationTemplateEntry = z.infer<typeof eventNotificationTemplateEntrySchema>
export type InvitationNotificationTemplateEntry = z.infer<typeof invitationNotificationTemplateEntrySchema>

export const schoolNotificationTemplateCatalogSchema = z.object({
  phonePolicy: schoolPhonePolicySchema.optional(),
  invitationSmsEnabled: z.boolean().default(false),
  announcementPublished: eventNotificationTemplateEntrySchema,
  reportCardPublished: eventNotificationTemplateEntrySchema,
  attendanceRecorded: eventNotificationTemplateEntrySchema,
  assessmentResultRecorded: eventNotificationTemplateEntrySchema,
  incidentRecorded: eventNotificationTemplateEntrySchema,
  assessmentDueSoon: eventNotificationTemplateEntrySchema,
  calendarEventReminder: eventNotificationTemplateEntrySchema,
  studentPhotoApproved: eventNotificationTemplateEntrySchema,
  studentPhotoRejected: eventNotificationTemplateEntrySchema,
  familyFeedbackOpened: eventNotificationTemplateEntrySchema,
  familyFeedbackReminder: eventNotificationTemplateEntrySchema,
  familyFeedbackPublished: eventNotificationTemplateEntrySchema,
  familyFeedbackPurgeReminder: eventNotificationTemplateEntrySchema,
  accountInvitation: invitationNotificationTemplateEntrySchema,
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
