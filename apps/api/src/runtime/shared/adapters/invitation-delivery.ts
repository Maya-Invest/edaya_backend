import type { NotifyWriter } from '@edaya/adaptor-notify'
import type { InvitationDeliveryPort } from '@edaya/core'
import type { Environment } from '@/runtime/shared/env/schema'
import { createNotifyInvitationDeliveryPort } from '@edaya/adaptor-notify'
import { noOpInvitationDeliveryPort } from '@edaya/core'
import { isNotifyConfigured } from '@/runtime/shared/adapters/notification-gateway'

export function resolveInvitationDelivery(
  env: Environment | undefined,
  options: { runtime?: NotifyWriter } = {},
): InvitationDeliveryPort {
  if (!env || env.RUNTIME === 'in-memory') {
    return noOpInvitationDeliveryPort
  }

  if (isNotifyConfigured(env) && options.runtime) {
    return createNotifyInvitationDeliveryPort(options.runtime)
  }

  throw new Error('The invitation writer must be initialized')
}
