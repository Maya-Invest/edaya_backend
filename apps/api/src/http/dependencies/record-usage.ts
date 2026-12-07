import type { Context } from 'hono'
import type { AppBindings } from '@/http/bindings'

// These read models are refreshed by web/mobile timers. Exclude the whole endpoint,
// including manual refreshes, so leaving a screen open cannot manufacture human activity.
const pollingPaths = new Set([
  '/core/inbox/unread-conversations',
  '/core/inbox/unresolved-count',
  '/core/imports/status',
  '/core/queries/unread-conversation-count',
  '/core/queries/unresolved-conversation-count',
  '/core/queries/list-conversations',
  '/core/queries/get-conversation',
  '/core/queries/get-teacher-timetable',
  '/core/entities/grade-scales/list',
  '/core/commands/mark-conversation-read',
  '/core/entities/grade-levels/one',
])
export function isSchoolBusinessActivity(path: string, method: string) {
  return path.startsWith('/core/')
    && !/^\/core\/(?:platform|platform-users|s2s-clients|service-accounts|authorization|onboarding|school-administration|files)(?:\/|$)/.test(path)
    && !/(?:\/count|\/unread-count|\/unresolved-count|\/account-status|\/effective-grants|\/permission-catalog)$/.test(path)
    && !pollingPaths.has(path)
    && !(method === 'GET' && /^\/core\/entities\/grade-levels\/[^/]+$/.test(path))
}

/** UTC activity is collected from successful business requests, starting at rollout. */
export async function recordAdministrationUsage(c: Context<AppBindings>) {
  const actor = c.var.actor
  const app = c.var.schoolApp
  const store = app?.repositories.administration
  if (!store || !actor || actor.kind === 'platform' || actor.kind === 'system')
    return
  const at = new Date()
  const path = c.req.path
  const business = isSchoolBusinessActivity(path, c.req.method)
  try {
    await app.atomicExecution.execute(async () => {
      if (actor.kind === 's2s')
        await store.recordIntegrationUsage(actor.actorId, c.res.status < 400, at)
      if (business && c.res.status >= 200 && c.res.status < 300)
        await store.recordUsage(actor.schoolId, actor.kind === 's2s' || (actor.kind === 'staff' && actor.accountKind === 'service') ? 'machine' : 'human', at)
    })
  }
  catch { c.var.logger?.warn({ event: 'administration.usage.failed' }, 'Usage recording failed') }
}
