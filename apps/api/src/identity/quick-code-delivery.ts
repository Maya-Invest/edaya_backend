import type { SmsRouterPort } from "@edaya/adaptor-sms";
import type { Environment } from "./env";
import { createAuthEmailSenders } from "./email";
import { createAppLogger } from "./logger";
import { methodEnabled, otpSmsEnabled } from "@/lib/sms-config";

export function quickCodeDelivery(env: Environment, sms: SmsRouterPort) {
  const email = createAuthEmailSenders(env, createAppLogger(env));
  function supports(kind: "email" | "phone", value: string, capture: boolean) {
    return kind === "email" ? methodEnabled(env, "otp", "email") && (email.canDeliverEmail || capture) : otpSmsEnabled(env) && sms.supports(value);
  }
  return { supports, async send(channel: "email" | "sms", to: string, code: string, expiry: number | null, attemptId: string, capture: boolean): Promise<"accepted" | "failed" | "uncertain"> {
    if (!supports(channel === "email" ? "email" : "phone", to, capture))
      return "failed";
    const end = expiry === null ? "sans expiration / no expiry" : new Date(expiry).toISOString();
    const body = `EDAYA · Code de connexion enseignant / Teacher sign-in code: ${code}. Expiration / Expiry: ${end}.`;
    if (channel === "email") {
      if (email.canDeliverEmail)
        await email.sendTeacherCode(to, body);
      return "accepted";
    }
    const result = await sms.send({ to, body, attemptId });
    return result.status === "rejected" ? "failed" : result.status;
  } };
}
