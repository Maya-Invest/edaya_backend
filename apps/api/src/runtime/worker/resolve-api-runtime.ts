/// <reference types="@cloudflare/workers-types" />
import type { Context } from 'hono'
import type { AppBindings } from '@/http/bindings'
import type { ApiRuntime } from '@/runtime/types'
import { publishSchoolChanges } from '@/cron/scheduler/runtime'
import { drainRequestAdministration, drainRequestNotifications, requestQueuedSchoolWork } from '@/runtime/shared/request-school-work'
import { buildWorkerApiRuntime } from '@/runtime/worker/build-runtime'

export async function resolveApiRuntime(c: Context<AppBindings>): Promise<ApiRuntime> {
  const existing = c.var.apiRuntime
  if (existing) {
    return existing
  }

  const runtime = await buildWorkerApiRuntime(c.env)
  c.set('apiRuntime', runtime)
  return runtime
}

export async function closeRequestApiRuntime(c: Context<AppBindings>): Promise<void> {
  if (c.env.RUNTIME !== 'worker') {
    return
  }

  const runtime = c.var.apiRuntime
  if (!runtime) {
    return
  }

  c.set('apiRuntime', undefined)

  const finish = async () => {
    try {
      if (!requestQueuedSchoolWork(c))
        return
      if (c.env.SCHEDULER_MODE === 'active') {
        await drainRequestAdministration(runtime, c)
        await publishSchoolChanges(runtime)
      }
      else {
        await drainRequestNotifications(runtime, c)
      }
    }
    finally {
      await runtime.close()
    }
  }

  const completion = finish()
  try {
    c.executionCtx.waitUntil(completion)
  }
  catch {
    // Hono throws on executionCtx when a fetch has no Worker execution context.
    await completion
  }
}
