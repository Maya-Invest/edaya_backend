import type { NotificationAttemptTrail, NotificationChannelTrail } from '@edaya/core'
import { describe, expect, test } from 'bun:test'
import { confirmChannel, inspectionChannel, PROVIDER_RECEIPT_FAILED } from '../../src/capabilities/notifications/inspection/confirmation'

const at = new Date('2026-11-01T10:00:00Z')

function attempt(overrides: Partial<NotificationAttemptTrail> = {}): NotificationAttemptTrail {
  return { attemptId: 'attempt-1', method: 'whatsapp', destination: '+2250700000001', status: 'sent', createdAt: at, updatedAt: at, receipts: [], ...overrides }
}

function channel(overrides: Partial<NotificationChannelTrail> = {}): NotificationChannelTrail {
  return { subjectId: 'login', channel: 'sms', method: 'whatsapp', status: 'sent', currentAttemptId: 'attempt-1', attempts: [attempt()], ...overrides }
}

function receipt(status: string) {
  return { receiptId: `r-${status}`, status, destination: '+2250700000001', providerMessageId: 'wamid', occurredAt: at }
}

describe('delivery confirmation levels never overstate the evidence', () => {
  test('WhatsApp receipts confirm delivery and reading', () => {
    expect(confirmChannel(channel({ attempts: [attempt({ receipts: [receipt('sent'), receipt('delivered')] })] })).level).toBe('confirmed_delivered')
    expect(confirmChannel(channel({ attempts: [attempt({ receipts: [receipt('delivered'), receipt('read')] })] })).level).toBe('read')
    // A late `delivered` webhook after `read` does not downgrade the channel.
    expect(confirmChannel(channel({ attempts: [attempt({ receipts: [receipt('read'), receipt('delivered')] })] })).level).toBe('read')
    expect(confirmChannel(channel({ transportStatus: 'delivered', attempts: [] })).level).toBe('confirmed_delivered')
  })

  test('a failure receipt after acceptance is reported as failed with a stable code', () => {
    expect(confirmChannel(channel({ attempts: [attempt({ receipts: [receipt('sent'), receipt('failed')] })] }))).toEqual({ level: 'failed', failureCode: PROVIDER_RECEIPT_FAILED })
  })

  test('email, SMS and push stop at accepted_only', () => {
    for (const trail of [
      channel({ channel: 'email', method: 'email', attempts: [attempt({ method: 'email' })] }),
      channel({ method: 'sms', attempts: [attempt({ method: 'sms' })] }),
      channel({ channel: 'push:guardian:device', method: 'push', attempts: [attempt({ method: 'push' })] }),
      // WhatsApp with only a `sent` receipt has not been confirmed delivered yet.
      channel({ attempts: [attempt({ receipts: [receipt('sent')] })] }),
      // The adapter-level `read` status alone is not a provider receipt.
      channel({ channel: 'email', status: 'read', attempts: [] }),
    ])
      expect(confirmChannel(trail).level).toBe('accepted_only')
  })

  test('in-flight and unknown states are uncertain', () => {
    expect(confirmChannel(channel({ status: 'uncertain', failureReason: 'SMS_DELIVERY_UNCERTAIN' }))).toEqual({ level: 'uncertain', failureCode: 'SMS_DELIVERY_UNCERTAIN' })
    expect(confirmChannel(channel({ status: 'sending', failureReason: undefined }))).toEqual({ level: 'uncertain', failureCode: 'DELIVERY_UNCERTAIN' })
    expect(confirmChannel(channel({ status: 'something-new' })).level).toBe('uncertain')
  })

  test('rejections and retryable failures are failed with their code', () => {
    expect(confirmChannel(channel({ channel: 'email', status: 'rejected', failureReason: 'EMAIL_ADDRESS_REJECTED' }))).toEqual({ level: 'failed', failureCode: 'EMAIL_ADDRESS_REJECTED' })
    expect(confirmChannel(channel({ status: 'failed', failureReason: undefined }))).toEqual({ level: 'failed', failureCode: 'NOTIFY_DELIVERY_FAILED' })
  })

  test('skipped channels carry their reason; queued channels are pending', () => {
    expect(confirmChannel(channel({ status: 'cancelled', failureReason: 'method_unavailable' }))).toEqual({ level: 'skipped', skipReason: 'method_unavailable' })
    expect(confirmChannel(channel({ status: 'pending' }))).toEqual({ level: 'pending' })
  })

  test('adapter channel keys map to public channels', () => {
    expect(inspectionChannel({ channel: 'email' })).toBe('email')
    expect(inspectionChannel({ channel: 'push:guardian:abc' })).toBe('push')
    expect(inspectionChannel({ channel: 'sms', method: 'whatsapp' })).toBe('whatsapp')
    expect(inspectionChannel({ channel: 'sms', method: 'sms' })).toBe('sms')
    expect(inspectionChannel({ channel: 'sms' })).toBe('sms')
  })
})
