import type { Context, MiddlewareHandler } from "hono";
import type { AppBindings } from "@/http/bindings";
import type { ApiRuntime } from "@/runtime/types";

import { observeSchoolWork } from "@edaya/adaptor-postgres";

export function trackRequestSchoolWork(handler: MiddlewareHandler<AppBindings>): MiddlewareHandler<AppBindings> {
  return (c, next) => observeSchoolWork(() => c.set("schoolWorkCommitted", true), () => handler(c, next));
}

/** Send queued school notifications and invitations after the request has committed. */
export async function drainRequestNotifications(
  runtime: ApiRuntime | undefined,
  c: Context<AppBindings>,
): Promise<void> {
  if (!runtime?.drainNotifications) {
    return;
  }

  try {
    await runtime.drainNotifications();
  }
  catch (error) {
    c.var.logger?.error?.({ err: error }, "notification drain failed");
  }
}
