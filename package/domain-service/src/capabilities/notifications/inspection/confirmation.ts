import type { NotificationAttemptTrail, NotificationChannelTrail } from '@edaya/core'

/**
 * How far a channel provably got. Never stronger than the evidence:
 * only a provider receipt can say `confirmed_delivered` or `read`.
 * `pending` is for a channel the dispatcher has not reached yet.
 */
export const NOTIFICATION_CONFIRMATION_LEVELS = ['read', 'confirmed_delivered', 'accepted_only', 'uncertain', 'failed', 'skipped', 'pending'] as const
export type NotificationConfirmationLevel = typeof NOTIFICATION_CONFIRMATION_LEVELS[number]

export const NOTIFICATION_INSPECTION_CHANNELS = ['email', 'sms', 'whatsapp', 'push'] as const
export type NotificationInspectionChannel = typeof NOTIFICATION_INSPECTION_CHANNELS[number]

/** Stable code when the provider accepted the message and a later receipt reported failure. */
export const PROVIDER_RECEIPT_FAILED = 'PROVIDER_RECEIPT_FAILED'

export interface ChannelConfirmation {
  level: NotificationConfirmationLevel
  failureCode?: string
  skipReason?: string
}

/** Adapter channel keys (`email`, `sms` + method, `push:<app>:<installation>`) to the public channel. */
export function inspectionChannel(trail: Pick<NotificationChannelTrail, 'channel' | 'method'>): NotificationInspectionChannel {
  if (trail.channel === 'email')
    return 'email'
  if (trail.channel === 'push' || trail.channel.startsWith('push:'))
    return 'push'
  return trail.method === 'whatsapp' ? 'whatsapp' : 'sms'
}

/** The attempt that produced the channel's current state. */
export function currentAttempt(trail: NotificationChannelTrail): NotificationAttemptTrail | undefined {
  return trail.attempts.find(attempt => attempt.attemptId === trail.currentAttemptId) ?? trail.attempts.at(-1)
}

// Same precedence the receipt writer uses: a later `read` outranks `delivered`, which outranks `failed`.
const RECEIPT_RANK: Record<string, number> = { sent: 1, failed: 2, delivered: 3, read: 4 }

function strongestReceipt(trail: NotificationChannelTrail): string | undefined {
  const attempt = currentAttempt(trail)
  const statuses = [trail.transportStatus, attempt?.transportStatus, ...(attempt?.receipts.map(receipt => receipt.status) ?? [])]
    .filter((status): status is string => Boolean(status && RECEIPT_RANK[status]))
  return statuses.sort((a, b) => RECEIPT_RANK[b]! - RECEIPT_RANK[a]!)[0]
}

export function confirmChannel(trail: NotificationChannelTrail): ChannelConfirmation {
  switch (trail.status) {
    case 'cancelled':
      return { level: 'skipped', skipReason: trail.failureReason ?? 'skipped' }
    case 'pending':
      return { level: 'pending' }
    case 'failed':
    case 'rejected':
      return { level: 'failed', failureCode: trail.failureReason ?? 'NOTIFY_DELIVERY_FAILED' }
    case 'sent':
    case 'read': {
      // Receipts exist only where the provider sends them (WhatsApp today). Email, SMS and push stop at acceptance.
      const receipt = strongestReceipt(trail)
      if (receipt === 'read')
        return { level: 'read' }
      if (receipt === 'delivered')
        return { level: 'confirmed_delivered' }
      if (receipt === 'failed')
        return { level: 'failed', failureCode: PROVIDER_RECEIPT_FAILED }
      return { level: 'accepted_only' }
    }
    default:
      // `sending`, `uncertain`, and anything unrecognised: the provider may or may not have it.
      return { level: 'uncertain', failureCode: trail.failureReason ?? 'DELIVERY_UNCERTAIN' }
  }
}
