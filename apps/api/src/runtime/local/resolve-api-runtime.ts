import type { Context } from 'hono'
import type { AppBindings } from '@/http/bindings'
import type { ApiRuntime } from '@/runtime/types'
import { publishSchoolChanges } from '@/cron/scheduler/runtime'
import { getApiRuntime } from '@/runtime/local/registry'
import { drainRequestAdministration, drainRequestNotifications, requestQueuedSchoolWork } from '@/runtime/shared/request-school-work'

export async function resolveApiRuntime(c: Context<AppBindings>): Promise<ApiRuntime> {
  const existing = c.var.apiRuntime
  if (existing) {
    return existing
  }

  const runtime = await getApiRuntime(c.env)
  c.set('apiRuntime', runtime)
  return runtime
}

export async function closeRequestApiRuntime(c: Context<AppBindings>): Promise<void> {
  const runtime = c.var.apiRuntime
  if (!runtime || !requestQueuedSchoolWork(c))
    return
  if (c.env?.SCHEDULER_MODE !== 'active') {
    await drainRequestNotifications(runtime, c)
    return
  }
  await drainRequestAdministration(runtime, c)
  try {
    await publishSchoolChanges(runtime)
  }
  catch (err) {
    c.var.logger?.error({ err }, 'scheduler publication failed after commit')
  }
}
