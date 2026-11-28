import type { BaseRepositoryInterface, CoreEntityKey, MessageDelivery } from '@edaya/core'
import type { AccessPolicies } from './access-policies'
import { Permission as P } from '@edaya/core'
import { AuthorizationError } from '../model/errors'

/** The directory permission that already shows a recipient profile's contacts to staff. */
const CONTACT_READ = {
  staff: ['staffMembers', P.STAFF_READ],
  teacher: ['teachers', P.STAFF_READ],
  guardian: ['guardians', P.PARENT_READ],
  student: ['students', P.STUDENT_READ],
} as const satisfies Record<string, readonly [CoreEntityKey, P]>

/**
 * Delivery inspection is a separate grant from COMMUNICATION_READ: it exposes
 * recipient destinations and provider identifiers. Reads stay in the actor's school.
 */
export class NotificationLogAccessPolicy {
  constructor(private readonly access: AccessPolicies) {}

  /** Message deliveries the actor may inspect; the scope is bound to `actor.schoolId`. */
  async deliveries(): Promise<BaseRepositoryInterface<MessageDelivery>> {
    const scope = await this.access.scope(P.NOTIFICATION_LOG_READ, 'messageDeliveries')
    return this.access.repositories.messageDeliveries.forAccess(scope)
  }

  /**
   * Full destinations show only to staff of the recipient's own school who can
   * already read that recipient profile. Everyone else sees masked contacts.
   */
  async revealsContact(delivery: MessageDelivery): Promise<boolean> {
    const actor = this.access.actor
    if (actor.kind !== 'staff' || delivery.schoolId !== actor.schoolId || !delivery.recipientKind || !delivery.recipientId)
      return false
    const [resource, permission] = CONTACT_READ[delivery.recipientKind]
    try {
      const scope = await this.access.scope(permission, resource)
      const repository = this.access.repositories[resource] as unknown as BaseRepositoryInterface<{ id: string }>
      return Boolean(await repository.forAccess(scope).findById(delivery.recipientId))
    }
    catch (error) {
      if (error instanceof AuthorizationError)
        return false
      throw error
    }
  }
}
