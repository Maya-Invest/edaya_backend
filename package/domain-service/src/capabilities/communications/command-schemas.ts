import { announcementSchema, announcementTargetSchema, messageDeliverySchema } from '@edaya/core'
import { z } from 'zod'
import { field, objectFromSchema } from '../shared/command-schema-fields'

/** Command input schemas for this capability; the API names them for OpenAPI. */

export const createAnnouncementInputSchema = objectFromSchema(announcementSchema)
  .omit({
    status: true,
    publishedAt: true,
  })

export const addTargetInputSchema = objectFromSchema(announcementTargetSchema)

export const publishAnnouncementInputSchema = z.object({
  announcementId: field.id(),
  publishedAt: field.optionalDate(),
})

export const archiveAnnouncementInputSchema = z.object({
  announcementId: field.id(),
})

export const recordDeliveryInputSchema = objectFromSchema(messageDeliverySchema)

export const materializeDeliveriesInputSchema = z.object({
  announcementId: field.id(),
})

export const applyDeliveryEventInputSchema = z.object({
  deliveryId: field.id(),
  status: z.enum(['sent', 'failed', 'read', 'cancelled']),
  providerMessageId: field.optionalString(),
  failureReason: field.optionalString(),
  occurredAt: field.optionalDate(),
})

export const markDeliveryReadInputSchema = z.object({
  deliveryId: field.id(),
  readAt: field.optionalDate(),
})

export const updateNotificationContactInputSchema = z.object({
  notificationEmail: field.optionalString().nullable(),
  notificationPhone: field.optionalString().nullable(),
})

export const registerPushDeviceInputSchema = z.object({
  appId: z.enum(['teacher', 'guardian', 'staff', 'student']),
  installationId: z.string().trim().min(1).max(128),
  token: z.string().min(1),
  provider: z.enum(['fcm', 'apns']).default('fcm'),
})

export const unregisterPushDeviceInputSchema = z.object({
  appId: z.enum(['teacher', 'guardian', 'staff', 'student']),
  installationId: z.string().trim().min(1).max(128),
  provider: z.enum(['fcm', 'apns']).default('fcm'),
})
