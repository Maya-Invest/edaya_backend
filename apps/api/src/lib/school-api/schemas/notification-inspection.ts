import { MessageDeliveryRecipientKind, MessageDeliveryStatus } from "@edaya/core";
import { NOTIFICATION_CONFIRMATION_LEVELS, NOTIFICATION_INSPECTION_CHANNELS } from "@edaya/service";
import { z } from "@hono/zod-openapi";

const confirmationLevelSchema = z.enum(NOTIFICATION_CONFIRMATION_LEVELS).openapi("NotificationConfirmationLevel", {
  description: "How far a channel provably got. `confirmed_delivered` and `read` need a provider receipt (WhatsApp only today); email, SMS and push stop at `accepted_only`.",
});
const inspectionChannelSchema = z.enum(NOTIFICATION_INSPECTION_CHANNELS).openapi("NotificationInspectionChannel");

const listFilterShape = {
  eventKey: z.string().min(1).optional(),
  announcementId: z.string().min(1).optional(),
  channel: inspectionChannelSchema.optional(),
  outcome: confirmationLevelSchema.optional(),
  recipientKind: z.nativeEnum(MessageDeliveryRecipientKind).optional(),
  recipientId: z.string().min(1).optional(),
  sourceKey: z.string().min(1).optional(),
  from: z.string().datetime().optional(),
  to: z.string().datetime().optional(),
  limit: z.number().int().min(1).max(200).optional(),
  offset: z.number().int().min(0).optional(),
};

export const listNotificationDeliveriesQuerySchema = z.object(listFilterShape).openapi("ListNotificationDeliveriesQuery");
export const getNotificationDeliveryInspectionQuerySchema = z.object({ deliveryId: z.string().min(1) }).openapi("GetNotificationDeliveryInspectionQuery");

export const listPlatformNotificationDeliveriesQuerySchema = z.object({ ...listFilterShape, schoolId: z.string().min(1).optional() }).openapi("ListPlatformNotificationDeliveriesQuery");
export const getPlatformNotificationDeliveryInspectionQuerySchema = z.object({ deliveryId: z.string().min(1), schoolId: z.string().min(1).optional() }).openapi("GetPlatformNotificationDeliveryInspectionQuery");

const deliverySummarySchema = z.object({
  id: z.string(),
  schoolId: z.string(),
  eventKey: z.string().optional(),
  announcementId: z.string().optional(),
  sourceKey: z.string().optional(),
  recipientKind: z.nativeEnum(MessageDeliveryRecipientKind).optional(),
  recipientId: z.string().optional(),
  title: z.string(),
  status: z.nativeEnum(MessageDeliveryStatus),
  providerMessageId: z.string().optional(),
  failureReason: z.string().optional(),
  sentAt: z.string().optional(),
  readAt: z.string().optional(),
  createdAt: z.string(),
  updatedAt: z.string(),
});

const channelOutcomeSchema = z.object({
  channel: inspectionChannelSchema,
  method: z.string().optional(),
  confirmation: confirmationLevelSchema,
  failureCode: z.string().optional(),
  skipReason: z.string().optional(),
});

const detailLevelSchema = z.enum(["full", "summary_only"]).openapi({ description: "`summary_only` once attempt detail has aged out with job retention." });

export const notificationDeliveryListResponseSchema = z.object({
  items: z.array(deliverySummarySchema.extend({
    detail: detailLevelSchema,
    notice: z.string().optional(),
    channels: z.array(channelOutcomeSchema),
  })),
  nextOffset: z.number().int().optional(),
}).openapi("NotificationDeliveryListResponse");

const receiptSchema = z.object({
  status: z.string(),
  destination: z.string().optional(),
  providerMessageId: z.string(),
  occurredAt: z.string(),
});

const attemptSchema = z.object({
  attemptId: z.string(),
  method: z.string(),
  destination: z.string().optional(),
  status: z.string(),
  accepted: z.boolean(),
  uncertain: z.boolean(),
  providerMessageId: z.string().optional(),
  failureCode: z.string().optional(),
  createdAt: z.string(),
  updatedAt: z.string(),
  receipts: z.array(receiptSchema),
});

export const notificationDeliveryInspectionResponseSchema = z.object({
  delivery: deliverySummarySchema,
  detail: detailLevelSchema,
  notice: z.string().optional(),
  contactsMasked: z.boolean(),
  job: z.object({ status: z.string(), failureReason: z.string().optional(), createdAt: z.string(), updatedAt: z.string() }).optional(),
  snapshot: z.object({
    language: z.string().optional(),
    content: z.object({
      push: z.object({ title: z.string(), body: z.string() }),
      email: z.object({ subject: z.string(), body: z.string() }),
      sms: z.object({ body: z.string() }),
    }),
    whatsapp: z.object({ mappingVersion: z.string().optional(), parameters: z.record(z.string()) }),
  }).optional(),
  channels: z.array(channelOutcomeSchema.extend({
    adapterChannel: z.string(),
    status: z.string(),
    destination: z.string().optional(),
    providerMessageId: z.string().optional(),
    uncertain: z.boolean(),
    attempts: z.array(attemptSchema),
  })),
}).openapi("NotificationDeliveryInspectionResponse");

/** Parse JSON filters into the service's typed input. */
export function notificationDeliveryFilters(payload: z.infer<typeof listNotificationDeliveriesQuerySchema>) {
  return { ...payload, from: payload.from ? new Date(payload.from) : undefined, to: payload.to ? new Date(payload.to) : undefined };
}
