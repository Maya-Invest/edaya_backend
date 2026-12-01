import { noOpNotificationGateway } from '@edaya/core'
import { describe, expect, it } from 'bun:test'
import {
  isNotifyConfigured,
  resolveNotificationGateway,
} from '@/runtime/shared/adapters/notification-gateway'
import { createPgliteTestEnv } from '../support/pglite-env'

describe('isNotifyConfigured', () => {
  it('is false on the in-memory runtime', () => {
    expect(isNotifyConfigured(createPgliteTestEnv())).toBe(false)
  })

  it('is true on local and worker', () => {
    expect(isNotifyConfigured(createPgliteTestEnv({
      RUNTIME: 'local',
      DATABASE_URL: 'pglite:.data/school',
    }))).toBe(true)
    expect(isNotifyConfigured(createPgliteTestEnv({
      RUNTIME: 'worker',
      DATABASE_URL: 'postgres://localhost/edaya',
    }))).toBe(true)
  })
})

describe('resolveNotificationGateway', () => {
  it('no-ops on the in-memory runtime', () => {
    expect(resolveNotificationGateway(createPgliteTestEnv())).toBe(noOpNotificationGateway)
  })
})
