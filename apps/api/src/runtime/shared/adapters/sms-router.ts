import type { SmsProviderPort, SmsRouterPort } from "@edaya/adaptor-sms";
import { createAfricasTalkingSms, createSmsRouter } from "@edaya/adaptor-sms";
import { z } from "zod";
import { methodEnabled, otpSmsEnabled, smsEnvironmentFields, validateSmsEnvironment } from "@/lib/sms-config";

const schema = z.object({ ...smsEnvironmentFields, NODE_ENV: z.string().optional(), PHONE_AUTH_MODE: z.enum(["disabled", "sms_only", "whatsapp_first"]).optional() }).superRefine(validateSmsEnvironment);

export function resolveSmsRouter(source: Record<string, unknown>, request?: (url: string, init: RequestInit) => Promise<Response>): SmsRouterPort {
  const env = schema.parse(source);
  const active = otpSmsEnabled(env) || (env.SMS_TRANSPORT === "router" && (methodEnabled(env, "business", "sms") || methodEnabled(env, "invitation", "sms")));
  const providers: Record<string, SmsProviderPort> = {};
  if (active) {
    providers.africas_talking = createAfricasTalkingSms({ username: env.AFRICAS_TALKING_USERNAME!, apiKey: env.AFRICAS_TALKING_API_KEY!, senderId: env.AFRICAS_TALKING_SENDER_ID, sandbox: env.AFRICAS_TALKING_SANDBOX }, request);
  }
  return createSmsRouter(active ? env.SMS_ROUTES : [], providers);
}
