import type { CronJobDispatchQueueBody } from '@/cron/cron-job-dispatch-payload'
import { listTemplateDefinitions } from '@edaya/adaptor-docs'

/// <reference types="@cloudflare/workers-types" />
import { isPaused, maintenanceResponse } from '@/operational-controls'

// AJV uses code generation, which Workers allow only during module initialization.
// Keep document validators eager while deferring the rest of the application.
listTemplateDefinitions()

export default {
  async fetch(request: Request, bindings: Record<string, unknown>, executionCtx: ExecutionContext) {
    if (isPaused(bindings, 'PAUSE_API'))
      return maintenanceResponse()
    // Initialize application schemas inside the event's CPU budget, once per isolate.
    const [{ default: app }, { parseRuntimeEnv }] = await Promise.all([
      import('@/app'),
      import('@/runtime/shared/env'),
    ])
    const env = parseRuntimeEnv(bindings, 'worker')
    return app.fetch(request, env, executionCtx)
  },

  async scheduled(controller: ScheduledController, bindings: Record<string, unknown>, ctx: ExecutionContext) {
    if (isPaused(bindings, 'PAUSE_SCHEDULER'))
      return
    const [{ parseRuntimeEnv }, { createAppLogger }, { buildWorkerApiRuntime }, { tickScheduler }] = await Promise.all([
      import('@/runtime/shared/env'),
      import('@/runtime/shared/adapters/pino-logger'),
      import('@/runtime/worker/build-runtime'),
      import('@/cron/scheduler/runtime'),
    ])
    const env = parseRuntimeEnv(bindings, 'worker')
    const logger = createAppLogger(env)
    if (env.SCHEDULER_MODE !== 'active') {
      // Worker cron runs only through the scheduler; inline mode exists for local and in-memory runtimes.
      logger.error({ event: 'scheduler.misconfigured', mode: env.SCHEDULER_MODE ?? 'inline' }, 'Worker cron requires SCHEDULER_MODE=active')
      return
    }
    const runtime = await buildWorkerApiRuntime(env)

    ctx.waitUntil((async () => {
      try {
        const asOf = new Date(controller.scheduledTime)
        const claimed = await tickScheduler(runtime, Math.max(Date.now(), asOf.getTime()))
        await runtime.drainAdministration?.()
        logger.info({ event: 'scheduler.tick', claimed, ...runtime.schedulerUsage?.(), scheduledAt: asOf.toISOString() }, 'D1 heartbeat completed')
      }
      catch (error) {
        logger.error({ event: 'cron.tick', err: error, cron: controller.cron }, 'cron heartbeat failed')
        throw error
      }
      finally {
        await runtime.close()
      }
    })())
  },

  async queue(batch: MessageBatch<CronJobDispatchQueueBody>, bindings: Record<string, unknown>) {
    if (isPaused(bindings, 'PAUSE_JOBS')) {
      batch.retryAll({ delaySeconds: 60 })
      return
    }
    const [{ parseRuntimeEnv }, { createAppLogger }, { buildWorkerApiRuntime }, { runCronQueueBatch }] = await Promise.all([
      import('@/runtime/shared/env'),
      import('@/runtime/shared/adapters/pino-logger'),
      import('@/runtime/worker/build-runtime'),
      import('@/cron/run-cron-queue-consumer'),
    ])
    const env = parseRuntimeEnv(bindings, 'worker')
    const logger = createAppLogger(env)
    const runtime = await buildWorkerApiRuntime(env)

    try {
      await runCronQueueBatch(runtime, batch, logger)
    }
    finally {
      await runtime.close()
    }
  },
} satisfies ExportedHandler<Record<string, unknown>, CronJobDispatchQueueBody>
