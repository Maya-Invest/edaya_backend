import type { Context } from 'hono'
import type { AppBindings } from '@/http/bindings'
import { expect, test } from 'bun:test'
import { recordAdministrationUsage } from '@/http/dependencies/record-usage'

test('polling read models do not keep a school human-active; real business and machine work stay separate', async () => {
  const usage: { schoolId: string, actor: string }[] = []
  const integrations: { id: string, succeeded: boolean }[] = []
  const request = async (path: string, status = 200, actor: object = { kind: 'staff', schoolId: 'school', accountKind: 'human' }, method = 'POST') => {
    const context = {
      req: { path, method },
      res: { status },
      var: { actor, schoolApp: {
        atomicExecution: { execute: (work: () => Promise<void>) => work() },
        repositories: { administration: {
          recordUsage: async (schoolId: string, actor: string) => { usage.push({ schoolId, actor }) },
          recordIntegrationUsage: async (id: string, succeeded: boolean) => { integrations.push({ id, succeeded }) },
        } },
      } },
    } as unknown as Context<AppBindings>
    await recordAdministrationUsage(context)
  }
  for (const path of ['/core/inbox/unread-conversations', '/core/inbox/unresolved-count', '/core/imports/status', '/core/queries/unread-conversation-count', '/core/queries/list-conversations', '/core/queries/get-conversation', '/core/queries/get-teacher-timetable', '/core/entities/grade-scales/list', '/core/commands/mark-conversation-read', '/core/entities/grade-levels/one', '/core/school-administration/capabilities'])
    await request(path)
  await request('/core/entities/grade-levels/grade-1', 200, undefined, 'GET')
  expect(usage).toEqual([])
  await request('/core/entities/students/list', 403)
  expect(usage).toEqual([])
  await request('/core/entities/students/list')
  await request('/core/entities/students/list', 200, { kind: 'staff', schoolId: 'school', accountKind: 'service' })
  await request('/core/entities/students/list', 403, { kind: 's2s', actorId: 'key', schoolId: 'school' })
  expect(usage).toEqual([{ schoolId: 'school', actor: 'human' }, { schoolId: 'school', actor: 'machine' }])
  expect(integrations).toEqual([{ id: 'key', succeeded: false }])
})
