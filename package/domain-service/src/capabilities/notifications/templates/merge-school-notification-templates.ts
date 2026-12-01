import type {
  ACCOUNT_INVITATION_TEMPLATE_KEY,
  EventNotificationTemplateEntry,
  EventNotificationTemplateKey,

  SchoolNotificationTemplateCatalog,
} from '@edaya/core'
import type {
  EventNotificationTemplateEntryPatch,
  SchoolNotificationTemplateDocumentPatchInput,
} from './document-schema'
import {
  EVENT_NOTIFICATION_TEMPLATE_KEYS,
  NOTIFICATION_TEMPLATE_FIELDS,
  schoolNotificationTemplateCatalogSchema,
} from '@edaya/core'

export type SchoolNotificationTemplateDocumentPatch = SchoolNotificationTemplateDocumentPatchInput

function mergeEventEntry(
  existing: EventNotificationTemplateEntry,
  patch: EventNotificationTemplateEntryPatch,
): EventNotificationTemplateEntry {
  return {
    enable_email: patch.enable_email ?? existing.enable_email,
    enable_push: patch.enable_push ?? existing.enable_push,
    enable_sms: patch.enable_sms ?? existing.enable_sms,
  }
}

/** Applies a settings patch: channel switches, phone policy, invitation SMS flag and default language. */
export function mergeSchoolNotificationTemplateDocument(
  existing: SchoolNotificationTemplateCatalog,
  patch: SchoolNotificationTemplateDocumentPatch,
): SchoolNotificationTemplateCatalog {
  const overlay: Partial<SchoolNotificationTemplateCatalog> = {
    phonePolicy: patch.phonePolicy,
    invitationSmsEnabled: patch.invitationSmsEnabled,
    defaultLocale: patch.defaultLocale,
  }

  for (const key of EVENT_NOTIFICATION_TEMPLATE_KEYS) {
    const entryPatch = patch[key]
    if (!entryPatch) {
      continue
    }
    const field = NOTIFICATION_TEMPLATE_FIELDS[key]
    overlay[field] = mergeEventEntry(existing[field] as EventNotificationTemplateEntry, entryPatch)
  }

  return mergeNotificationTemplateCatalogs(existing, overlay)
}

export function mergeNotificationTemplateCatalogs(
  base: SchoolNotificationTemplateCatalog,
  overlay: Partial<SchoolNotificationTemplateCatalog>,
): SchoolNotificationTemplateCatalog {
  const merged: SchoolNotificationTemplateCatalog = {
    ...base,
    phonePolicy: overlay.phonePolicy ?? base.phonePolicy,
    invitationSmsEnabled: overlay.invitationSmsEnabled ?? base.invitationSmsEnabled,
    defaultLocale: overlay.defaultLocale ?? base.defaultLocale,
  }

  for (const key of EVENT_NOTIFICATION_TEMPLATE_KEYS) {
    const field = NOTIFICATION_TEMPLATE_FIELDS[key]
    const overlayEntry = overlay[field]
    if (overlayEntry) {
      merged[field] = overlayEntry
    }
  }

  return schoolNotificationTemplateCatalogSchema.parse(merged)
}

export function catalogFieldForKey(
  key: EventNotificationTemplateKey | typeof ACCOUNT_INVITATION_TEMPLATE_KEY,
): typeof NOTIFICATION_TEMPLATE_FIELDS[typeof key] {
  return NOTIFICATION_TEMPLATE_FIELDS[key]
}
