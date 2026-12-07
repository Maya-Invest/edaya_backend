import type { SchoolNotificationTemplateCatalog } from '../document-schema'
import { schoolNotificationTemplateCatalogSchema } from '../document-schema'

/**
 * Default school notification settings: every event on email and push, phone off, French default
 * language. Wording is not stored per school; it comes from `@edaya/notification-templates`.
 */
export async function buildDefaultNotificationTemplateDocument(): Promise<SchoolNotificationTemplateCatalog> {
  return schoolNotificationTemplateCatalogSchema.parse({ invitationSmsEnabled: false })
}
