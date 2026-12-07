import type { Context, MiddlewareHandler } from 'hono'
import type { AppBindings } from '@/http/bindings'
import type { ApiRuntime } from '@/runtime/types'

import { observeSchoolWork } from '@edaya/adaptor-postgres'

export function trackRequestSchoolWork(handler: MiddlewareHandler<AppBindings>): MiddlewareHandler<AppBindings> {
  return (c, next) => observeSchoolWork(() => c.set('schoolWorkCommitted', true), () => handler(c, next))
}

const READ_ROUTE = /\/core\/(?:queries\/|entities\/[^/]+\/(?:list|one|count)$)/

/**
 * Whether the request may have queued background work. A school transaction flags scheduler work it
 * commits, but notification jobs (identity invitations included) are written through the notification
 * store's own connection and never flag the request, so every mutating request counts. Reads, including
 * the POST query and entity list/one/count routes, do not.
 */
export function requestQueuedSchoolWork(c: Context<AppBindings>): boolean {
  if (c.var.schoolWorkCommitted)
    return true
  return !['GET', 'HEAD', 'OPTIONS'].includes(c.req.method) && !READ_ROUTE.test(c.req.path)
}

/** Send queued school notifications and invitations after the request has committed. */
export async function drainRequestNotifications(
  runtime: ApiRuntime | undefined,
  c: Context<AppBindings>,
): Promise<void> {
  if (!runtime?.drainNotifications) {
    return
  }

  try {
    await runtime.drainNotifications()
  }
  catch (error) {
    c.var.logger?.error?.({ err: error }, 'notification drain failed')
  }
}

/** Platform work has no school scheduling signal and must also drain in active scheduler mode. */
export async function drainRequestAdministration(runtime: ApiRuntime, c: Context<AppBindings>): Promise<void> {
  try {
    await runtime.drainAdministration?.()
  }
  catch {
    c.var.logger?.error?.({ event: 'administration.drain.failed' }, 'Administration work remains pending')
  }
}
