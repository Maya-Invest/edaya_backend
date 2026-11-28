import type { EmailTransportPort, SchoolDeliveryAdapters, WhatsAppTemplateStatusLookup } from "@edaya/core";
import type { SmsRouterPort } from "@edaya/adaptor-sms";
import { SmsBusinessPhone, SmsInvitationPhone } from "@edaya/adaptor-sms";
import { WhatsAppBusinessPhone, WhatsAppClient, WhatsAppInvitationPhone } from "@edaya/adaptor-whatsapp";
import type { BusinessTemplates, InvitationTemplates } from "@edaya/adaptor-whatsapp";
import { CloudflareBusinessEmail, CloudflareInvitationEmail } from "@edaya/adaptor-cloudflare-email";
import { FcmBusinessPush } from "@edaya/adaptor-fcm";
import type { FcmTransport } from "@edaya/adaptor-fcm";
import { resolveEmailFrom } from "@edaya/adaptor-notify";
import { methodEnabled } from "@/lib/sms-config";
import type { Environment } from "../env/schema";

export function whatsAppClient(env: Environment): WhatsAppClient | undefined {
  return env.WHATSAPP_ACCESS_TOKEN && env.WHATSAPP_PHONE_NUMBER_ID && env.WHATSAPP_API_VERSION
    ? new WhatsAppClient({ token: env.WHATSAPP_ACCESS_TOKEN, phoneId: env.WHATSAPP_PHONE_NUMBER_ID, version: env.WHATSAPP_API_VERSION })
    : undefined;
}

/** `templateStatus` blocks WhatsApp variants Meta reports as paused, rejected or disabled, for sends and previews alike. */
export function schoolPhoneAdapters(env: Environment, sms: SmsRouterPort, templateStatus?: WhatsAppTemplateStatusLookup): Pick<SchoolDeliveryAdapters, "invitationPhone" | "businessPhone"> {
  const adapters: Pick<SchoolDeliveryAdapters, "invitationPhone" | "businessPhone"> = { invitationPhone: {}, businessPhone: {} };
  if (env.SMS_TRANSPORT === "router") {
    if (methodEnabled(env, "invitation", "sms"))
      adapters.invitationPhone.sms = new SmsInvitationPhone(sms);
    if (methodEnabled(env, "business", "sms"))
      adapters.businessPhone.sms = new SmsBusinessPhone(sms);
  }
  const invitation = methodEnabled(env, "invitation", "whatsapp") && env.WHATSAPP_INVITATION_TEMPLATES;
  const business = methodEnabled(env, "business", "whatsapp") && env.WHATSAPP_BUSINESS_TEMPLATES;
  if (invitation || business) {
    if (!env.WHATSAPP_ACCESS_TOKEN || !env.WHATSAPP_PHONE_NUMBER_ID || !env.WHATSAPP_API_VERSION || !env.WHATSAPP_APP_SECRET || !env.WHATSAPP_WEBHOOK_VERIFY_TOKEN || !env.WHATSAPP_BUSINESS_ACCOUNT_ID)
      throw new Error("WhatsApp school delivery requires sender, credentials and receipt configuration");
    const client = new WhatsAppClient({ token: env.WHATSAPP_ACCESS_TOKEN, phoneId: env.WHATSAPP_PHONE_NUMBER_ID, version: env.WHATSAPP_API_VERSION });
    if (invitation)
      adapters.invitationPhone.whatsapp = new WhatsAppInvitationPhone(client, JSON.parse(invitation) as InvitationTemplates, templateStatus);
    if (business)
      adapters.businessPhone.whatsapp = new WhatsAppBusinessPhone(client, JSON.parse(business) as BusinessTemplates, templateStatus);
  }
  return adapters;
}

export function schoolDeliveryAdapters(env: Environment, phones: ReturnType<typeof schoolPhoneAdapters>, email: EmailTransportPort, fcm: FcmTransport): SchoolDeliveryAdapters {
  const from = resolveEmailFrom(env);
  return { ...phones, invitationEmail: methodEnabled(env, "invitation", "email") ? new CloudflareInvitationEmail(email, from) : undefined, businessEmail: methodEnabled(env, "business", "email") ? new CloudflareBusinessEmail(email, from) : undefined, businessPush: methodEnabled(env, "business", "push") ? new FcmBusinessPush(fcm) : undefined };
}
