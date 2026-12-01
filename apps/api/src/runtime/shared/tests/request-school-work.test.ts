import type { Context } from 'hono'
import type { AppBindings } from '@/http/bindings'
import { describe, expect, it } from 'bun:test'
import { requestQueuedSchoolWork } from '@/runtime/shared/request-school-work'

function request(method: string, path: string, schoolWorkCommitted?: boolean) {
  return { req: { method, path }, var: { schoolWorkCommitted } } as unknown as Context<AppBindings>
}

describe('requestQueuedSchoolWork', () => {
  it('counts flagged school work and every mutating request', () => {
    expect(requestQueuedSchoolWork(request('POST', '/core/entities/students/list', true))).toBe(true)
    expect(requestQueuedSchoolWork(request('POST', '/core/commands/submit-attendance'))).toBe(true)
    // Invitations are queued through the notification store, which never flags the school transaction.
    expect(requestQueuedSchoolWork(request('POST', '/auth/edaya/invitations'))).toBe(true)
    expect(requestQueuedSchoolWork(request('DELETE', '/core/entities/schedules/s1'))).toBe(true)
  })

  it('skips reads, including the POST read routes', () => {
    expect(requestQueuedSchoolWork(request('GET', '/core/entities/students/s1'))).toBe(false)
    expect(requestQueuedSchoolWork(request('POST', '/core/queries/get-attendance-call'))).toBe(false)
    for (const action of ['list', 'one', 'count'])
      expect(requestQueuedSchoolWork(request('POST', `/core/entities/attendance-records/${action}`))).toBe(false)
  })
})
