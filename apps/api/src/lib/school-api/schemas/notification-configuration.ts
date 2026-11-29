import { NOTIFICATION_TEMPLATE_FIELDS, schoolPhonePolicySchema } from "@edaya/core";
import { EVENT_NOTIFICATION_TEMPLATE_KEYS, NOTIFICATION_PREVIEW_CHANNELS } from "@edaya/service";
import { z } from "@hono/zod-openapi";

const localeSchema = z.enum(["fr", "en"]);
const purposeSchema = z.enum(["business", "invitation"]);
const adapterChannelSchema = z.enum(["email", "push", "sms", "whatsapp"]);
const templateStatusSchema = z.enum(["approved", "pending", "paused", "rejected", "disabled", "unknown"]).openapi("WhatsAppTemplateStatus");

const eventChannelsSchema = z.object({ enable_email: z.boolean(), enable_push: z.boolean(), enable_sms: z.boolean() }).openapi("NotificationEventSwitches");
const eventFields = Object.fromEntries(EVENT_NOTIFICATION_TEMPLATE_KEYS.map(key => [NOTIFICATION_TEMPLATE_FIELDS[key], eventChannelsSchema])) as Record<(typeof NOTIFICATION_TEMPLATE_FIELDS)[typeof EVENT_NOTIFICATION_TEMPLATE_KEYS[number]], typeof eventChannelsSchema>;

const settingsSchema = z.object({
  schoolId: z.string(),
  defaultLocale: localeSchema,
  invitationSmsEnabled: z.boolean(),
  phonePolicy: schoolPhonePolicySchema.optional(),
  accountInvitation: z.object({}),
  updatedAt: z.string().optional().openapi({ description: "Send back as `expectedUpdatedAt` to reject a stale update." }),
  ...eventFields,
}).openapi("SchoolNotificationSettings");

const availabilitySchema = z.object({
  adapters: z.array(z.object({
    purpose: purposeSchema,
    channel: adapterChannelSchema,
    configured: z.boolean(),
    healthy: z.boolean(),
    reason: z.string().optional().openapi({ description: "`DISABLED_IN_CONFIGURATION`, `PROVIDER_REJECTING`, `WHATSAPP_STATUS_UNKNOWN` or `WHATSAPP_VARIANT_UNAVAILABLE`." }),
    recentRejections: z.number().int(),
  })),
  whatsappVariants: z.array(z.object({ purpose: purposeSchema, key: z.string(), audience: z.enum(["family", "staff"]).optional(), locale: localeSchema, name: z.string(), language: z.string(), status: templateStatusSchema })),
}).openapi("NotificationAvailability");

export const getSchoolNotificationConfigurationQuerySchema = z.object({}).strict().openapi("GetSchoolNotificationConfigurationQuery");
export const schoolNotificationConfigurationResponseSchema = z.object({
  settings: settingsSchema,
  availability: availabilitySchema.optional(),
}).openapi("SchoolNotificationConfiguration");

export const getNotificationTemplatePreviewQuerySchema = z.object({
  event: z.enum([...EVENT_NOTIFICATION_TEMPLATE_KEYS, "account_invitation"]),
  channel: z.enum(NOTIFICATION_PREVIEW_CHANNELS),
  locale: localeSchema,
}).strict().openapi("GetNotificationTemplatePreviewQuery");

const previewContentSchema = z.object({
  subject: z.string().optional(),
  title: z.string().optional(),
  html: z.string().optional(),
  text: z.string().optional(),
  buttons: z.array(z.object({ label: z.string().optional(), url: z.string().optional() })).optional(),
  sms: z.object({ encoding: z.enum(["gsm7", "ucs2"]), length: z.number().int(), segments: z.number().int() }).optional(),
  whatsapp: z.object({ templateName: z.string(), language: z.string(), parameters: z.array(z.string()), status: templateStatusSchema }).optional(),
}).openapi("NotificationPreviewContent");

export const notificationTemplatePreviewResponseSchema = z.object({
  event: z.string(),
  channel: z.enum(NOTIFICATION_PREVIEW_CHANNELS),
  locale: localeSchema,
  available: z.boolean(),
  content: previewContentSchema.optional(),
  reason: z.string().optional(),
}).openapi("NotificationTemplatePreview");
