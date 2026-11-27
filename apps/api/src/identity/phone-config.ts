import { methodEnabled, otpSmsEnabled } from "@/lib/sms-config";
import type { SmsRoute } from "@edaya/adaptor-sms";
import { z } from "zod";

function json(value: unknown) {
  if (typeof value !== "string")
    return value;
  try {
    return JSON.parse(value) as unknown;
  }
  catch { return value; }
}
const template = z.object({ name: z.string().min(1).regex(/^[a-z0-9_]+$/), language: z.string().min(2).max(16) }).strict();
export const templatesSchema = z.preprocess(json, z.object({ fr: template, en: template }).strict());

/** Intersect transport routes with the existing CI mobile authentication policy. */
export function phoneSmsPrefixes(routes: readonly SmsRoute[]): string[] {
  return [...new Set(routes.filter(route => route.prefix.length <= 14 && ["+22501", "+22505", "+22507"].some(prefix => prefix.startsWith(route.prefix) || route.prefix.startsWith(prefix))).map(route => route.prefix.length < 4 ? "+225" : route.prefix))];
}

export function phoneMethods(env: { PHONE_AUTH_MODE: string; SMS_ROUTES: readonly SmsRoute[]; OTP_SMS_ENABLED?: boolean; DISABLED_MESSAGING_ADAPTERS?: readonly string[] }) {
  const sms = otpSmsEnabled(env) && phoneSmsPrefixes(env.SMS_ROUTES).length > 0;
  const whatsapp = env.PHONE_AUTH_MODE === "whatsapp_first" && methodEnabled(env, "otp", "whatsapp");
  const channels = [...(whatsapp ? ["whatsapp" as const] : []), ...(sms ? ["sms" as const] : [])];
  return { key: "phone_otp", kind: "phone", available: channels.length > 0, channels, defaultChannel: channels[0], methodPrefixes: { ...(sms ? { sms: phoneSmsPrefixes(env.SMS_ROUTES) } : {}), ...(whatsapp ? { whatsapp: ["+22501", "+22505", "+22507"] } : {}) }, countries: channels.length ? ["CI"] : [], prefixes: whatsapp ? ["+22501", "+22505", "+22507"] : sms ? phoneSmsPrefixes(env.SMS_ROUTES) : [] };
}
