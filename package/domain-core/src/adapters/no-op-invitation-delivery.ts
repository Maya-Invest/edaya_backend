import type { InvitationDeliveryPort } from '../ports/gateways/invitation-delivery'

export const noOpInvitationDeliveryPort: InvitationDeliveryPort = {
  deliver: async () => {},
  revoke: async () => {},
}
