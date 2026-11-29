import type { NotificationDeliveryListFilters } from './inspection/read-model'
import { BaseServiceWorkflow } from '../shared/base-service-workflow'
import { inspectDelivery, listInspectedDeliveries } from './inspection/read-model'

/**
 * School-scoped delivery inspection (NOTIFICATION_LOG_READ). Read-only: re-sending
 * stays with the existing invitation resend. No provider recheck: receipts arrive only by webhook.
 */
export class NotificationInspectionWorkflow extends BaseServiceWorkflow {
  private async context() {
    const policy = this.baseService.access.notificationLog
    return {
      deliveries: await policy.deliveries(),
      inspection: this.baseService.notificationGateway.inspection,
      revealsContact: policy.revealsContact.bind(policy),
    }
  }

  async list(filters: NotificationDeliveryListFilters = {}) {
    return listInspectedDeliveries(await this.context(), filters)
  }

  async detail(input: { deliveryId: string }) {
    return inspectDelivery(await this.context(), input.deliveryId)
  }
}
