import { createInvitationSecurity, transientInvitationSecurity } from "@edaya/service";
import type { Environment } from "./env/schema";

export function invitationSecurity(env?: Environment) {
  if (env?.BETTER_AUTH_SECRET)
    return createInvitationSecurity(env.BETTER_AUTH_SECRET);
  if (env?.NODE_ENV === "production" || env?.RUNTIME === "worker")
    throw new Error("Invitation security requires a configured secret");
  if (env?.RUNTIME === "local" && env.NODE_ENV === "development")
    return createInvitationSecurity("local-account-secret-at-least-32-characters");
  return transientInvitationSecurity;
}
