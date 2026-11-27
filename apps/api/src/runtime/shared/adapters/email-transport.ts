import type { EmailTransportPort } from "@edaya/core";
import { createCloudflareEmailTransport, createLocalEmailBinding } from "@edaya/adaptor-cloudflare-email";
import { createLogEmailTransport } from "@edaya/adaptor-notify";
import type { Environment } from "@/runtime/shared/env/schema";

export function resolveEmailTransport(
  env: Environment,
  log: (message: string, extra?: Record<string, unknown>) => void,
): EmailTransportPort {
  if (env.NODE_ENV === "test" && env.EMAIL)
    return createCloudflareEmailTransport(env.EMAIL);
  if (env.EMAIL_TRANSPORT === "smtp") {
    throw new Error("SMTP email transport is not implemented yet — set EMAIL_TRANSPORT=cloudflare or log");
  }
  if (env.RUNTIME === "worker" && env.EMAIL_TRANSPORT !== "log") {
    if (!env.EMAIL) {
      throw new Error("EMAIL_TRANSPORT=cloudflare requires the EMAIL send_email binding");
    }
    return createCloudflareEmailTransport(env.EMAIL);
  }
  const local = createLocalEmailBinding(env, log);
  if (local)
    return createCloudflareEmailTransport(local);
  if (env.EMAIL_TRANSPORT === "cloudflare")
    throw new Error("Cloudflare email delivery requires a configured transport");
  return createLogEmailTransport(log);
}
