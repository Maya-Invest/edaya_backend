import type {
  AdapterAvailability,
  AdapterPreview,
  BusinessEmailPort,
  BusinessPhonePort,
  BusinessPushPort,
  InvitationEmailPort,
  InvitationPhonePort,
  NotificationAdapterChannel,
  NotificationAvailability,
  NotificationMessagingPort,
  NotificationPreviewRequest,
  NotificationPurpose,
  SchoolDeliveryAdapters,
  WhatsAppTemplateVariant,
  WhatsAppVariantAvailability,
} from "@edaya/core";
import type { NotifySql } from "./store/types";
import { listWhatsAppTemplateStatuses } from "./whatsapp-templates";

const CHANNELS: Record<NotificationPurpose, readonly NotificationAdapterChannel[]> = {
  business: ["email", "push", "sms", "whatsapp"],
  invitation: ["email", "sms", "whatsapp"],
};

function adapterFor(adapters: SchoolDeliveryAdapters | undefined, purpose: NotificationPurpose, channel: NotificationAdapterChannel): BusinessEmailPort | InvitationEmailPort | BusinessPushPort | BusinessPhonePort | InvitationPhonePort | undefined {
  if (!adapters)
    return undefined;
  if (channel === "email")
    return purpose === "business" ? adapters.businessEmail : adapters.invitationEmail;
  if (channel === "push")
    return purpose === "business" ? adapters.businessPush : undefined;
  return purpose === "business" ? adapters.businessPhone[channel] : adapters.invitationPhone[channel];
}

interface AttemptCounts { purpose: NotificationPurpose; method: string; rejected: number; delivered: number }

/** Availability and previews computed from the same adapters the dispatcher sends with. */
export function createNotifyMessagingPort(sql: NotifySql, adapters: SchoolDeliveryAdapters | undefined): NotificationMessagingPort {
  return {
    async availability(): Promise<NotificationAvailability> {
      const counts = await sql.query<AttemptCounts>(`SELECT purpose, method,
          count(*) FILTER (WHERE status = 'rejected')::int AS rejected,
          count(*) FILTER (WHERE status IN ('sent', 'read'))::int AS delivered
        FROM notify.delivery_attempts WHERE updated_at > clock_timestamp() - interval '24 hours'
        GROUP BY purpose, method`);
      const statuses = new Map((await listWhatsAppTemplateStatuses(sql)).map(template => [`${template.name}\0${template.language}`, template.status]));

      const whatsappVariants: WhatsAppVariantAvailability[] = [];
      const adapterRows: AdapterAvailability[] = [];
      for (const purpose of ["business", "invitation"] as const) {
        for (const channel of CHANNELS[purpose]) {
          const adapter = adapterFor(adapters, purpose, channel);
          const count = counts.find(row => row.purpose === purpose && row.method === channel);
          const recentRejections = count?.rejected ?? 0;
          if (!adapter) {
            adapterRows.push({ purpose, channel, configured: false, healthy: false, reason: "DISABLED_IN_CONFIGURATION", recentRejections });
            continue;
          }
          let reason: string | undefined;
          if (recentRejections > 0 && (count?.delivered ?? 0) === 0)
            reason = "PROVIDER_REJECTING";
          if (channel === "whatsapp") {
            const variants: readonly WhatsAppTemplateVariant[] = "templateVariants" in adapter && adapter.templateVariants ? adapter.templateVariants() : [];
            const states = variants.map(variant => ({ ...variant, status: statuses.get(`${variant.name}\0${variant.language}`) ?? "unknown" as const }));
            whatsappVariants.push(...states);
            if (states.some(variant => variant.status === "unknown"))
              reason ??= "WHATSAPP_STATUS_UNKNOWN";
            if (states.some(variant => variant.status !== "approved" && variant.status !== "unknown"))
              reason = "WHATSAPP_VARIANT_UNAVAILABLE";
          }
          adapterRows.push({ purpose, channel, configured: true, healthy: !reason, ...(reason ? { reason } : {}), recentRejections });
        }
      }
      return { adapters: adapterRows, whatsappVariants };
    },

    async preview(request: NotificationPreviewRequest): Promise<AdapterPreview> {
      const unavailable = { available: false as const, reason: "DISABLED_IN_CONFIGURATION" };
      if (request.purpose === "invitation") {
        if (request.channel === "email")
          return adapters?.invitationEmail?.previewInvitationEmail?.(request.message) ?? unavailable;
        return adapters?.invitationPhone[request.channel]?.previewInvitationPhone?.(request.message) ?? unavailable;
      }
      if (request.channel === "email")
        return adapters?.businessEmail?.previewBusinessEmail?.(request.message) ?? unavailable;
      if (request.channel === "push")
        return adapters?.businessPush?.previewBusinessPush?.(request.message) ?? unavailable;
      return adapters?.businessPhone[request.channel]?.previewBusinessPhone?.(request.message) ?? unavailable;
    },
  };
}
