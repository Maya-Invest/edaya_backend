import type { SchoolNotificationTemplateCatalog } from '@edaya/core'
import { notificationLocaleSchema, schoolNotificationTemplateCatalogSchema } from '@edaya/core'
import { z } from 'zod'

export {
  type EventNotificationTemplateEntry,
  eventNotificationTemplateEntrySchema,
  type InvitationNotificationTemplateEntry,
  invitationNotificationTemplateEntrySchema,
  type SchoolNotificationTemplateCatalog,
  schoolNotificationTemplateCatalogSchema,
  type SchoolNotificationTemplateDocument,
  schoolNotificationTemplateDocumentSchema,
} from '@edaya/core'

/** Channel switches for one event. Strict: message wording can no longer be written per school. */
const eventEntryPatchSchema = z.object({
  enable_email: z.boolean().optional(),
  enable_push: z.boolean().optional(),
  enable_sms: z.boolean().optional(),
}).strict()

export const schoolNotificationTemplateDocumentPatchSchema = z.object({
  'phonePolicy': schoolNotificationTemplateCatalogSchema.shape.phonePolicy,
  'invitationSmsEnabled': z.boolean().optional(),
  'defaultLocale': notificationLocaleSchema.optional(),
  'announcement.published': eventEntryPatchSchema.optional(),
  'report_card.published': eventEntryPatchSchema.optional(),
  'attendance.recorded': eventEntryPatchSchema.optional(),
  'assessment.result_recorded': eventEntryPatchSchema.optional(),
  'incident.recorded': eventEntryPatchSchema.optional(),
  'assessment.due_soon': eventEntryPatchSchema.optional(),
  'calendar.event_reminder': eventEntryPatchSchema.optional(),
  'student_photo.approved': eventEntryPatchSchema.optional(),
  'student_photo.rejected': eventEntryPatchSchema.optional(),
  'family_feedback.opened': eventEntryPatchSchema.optional(),
  'family_feedback.reminder': eventEntryPatchSchema.optional(),
  'family_feedback.published': eventEntryPatchSchema.optional(),
  'family_feedback.purge_reminder': eventEntryPatchSchema.optional(),
}).strict()

export type SchoolNotificationTemplateDocumentPatchInput = z.infer<
  typeof schoolNotificationTemplateDocumentPatchSchema
>

export function assertNotificationTemplateDocumentComplete(
  document: SchoolNotificationTemplateCatalog,
): void {
  schoolNotificationTemplateCatalogSchema.parse(document)
}

export type EventNotificationTemplateEntryPatch = z.infer<typeof eventEntryPatchSchema>
