import type { OtpDeliveryPort, OtpPhonePort } from "@edaya/account";
import type { SmsRouterPort } from "@edaya/adaptor-sms";
import { SmsOtpPhone } from "@edaya/adaptor-sms";
import { WhatsAppClient, WhatsAppOtpPhone } from "@edaya/adaptor-whatsapp";
import type { Environment } from "./env";
import { createAuthEmailSenders } from "./email";
import { createAppLogger } from "./logger";
import { methodEnabled, otpSmsEnabled } from "@/lib/sms-config";
import { resolveSmsRouter } from "@/runtime/shared/adapters/sms-router";

export function createOtpDelivery(env: Environment, send: (url: string, init: RequestInit) => Promise<Response> = fetch, sms: SmsRouterPort = resolveSmsRouter(env, send)): OtpDeliveryPort {
  const { otpEmail } = createAuthEmailSenders(env, createAppLogger(env));
  const phones = new Map<"sms" | "whatsapp", OtpPhonePort>();
  if (otpSmsEnabled(env))
    phones.set("sms", new SmsOtpPhone(sms));
  if (methodEnabled(env, "otp", "whatsapp") && env.PHONE_AUTH_MODE === "whatsapp_first" && env.WHATSAPP_ACCESS_TOKEN && env.WHATSAPP_PHONE_NUMBER_ID && env.WHATSAPP_API_VERSION && env.WHATSAPP_AUTH_TEMPLATES) {
    const client = new WhatsAppClient({ token: env.WHATSAPP_ACCESS_TOKEN, phoneId: env.WHATSAPP_PHONE_NUMBER_ID, version: env.WHATSAPP_API_VERSION }, send);
    phones.set("whatsapp", new WhatsAppOtpPhone(client, env.WHATSAPP_AUTH_TEMPLATES));
  }
  return { async send(input) {
    const message = { ...input, attemptId: input.attemptId ?? crypto.randomUUID(), locale: input.locale ?? "fr", validityMinutes: 5 } as const;
    if (input.channel === "email") {
      if (!methodEnabled(env, "otp", "email"))
        return { status: "failed" };
      const result: import("@edaya/account").SubmissionResult = await otpEmail.sendOtpEmail(message);
      return result.status === "accepted" ? { status: "accepted", messageId: result.providerMessageId } : { status: result.status === "rejected" ? "failed" : "uncertain" };
    }
    const adapter = phones.get(input.channel);
    if (!adapter?.supports(message.destination))
      return { status: "failed" };
    const result = await adapter.sendOtpPhone(message);
    return result.status === "accepted" ? { status: "accepted", messageId: result.providerMessageId } : { status: result.status === "rejected" ? "failed" : "uncertain" };
  } };
}
