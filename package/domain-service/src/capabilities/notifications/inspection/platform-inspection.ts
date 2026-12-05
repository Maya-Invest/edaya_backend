import type { NotificationGatewayPort, NotificationInspectionPort } from '@edaya/core'
import type { SchoolRepositories } from '../../../ports/school-repositories'
import type { ActorMetadata } from '../access'
import type { NotificationDeliveryListFilters } from './read-model'
import { randomUUID } from 'node:crypto'
import { BusinessRuleViolationError } from '@edaya/core'
import { repositoriesOf } from '../../shared/repositories'
import { PlatformPolicies } from '../access'
import { inspectDelivery, listInspectedDeliveries } from './read-model'

export interface PlatformInspectionDeps {
  actor: ActorMetadata
  repositories: Pick<SchoolRepositories, 'messageDeliveries' | 'platformUsers'>
  notificationGateway: NotificationGatewayPort
}

/** Platform reads are audited; without an audit sink the read is refused. */
function requireInspection(gateway: NotificationGatewayPort): NotificationInspectionPort {
  if (!gateway.inspection)
    throw new BusinessRuleViolationError('NOTIFICATION_INSPECTION_UNAVAILABLE', 'Delivery inspection is not available from this notification adapter')
  return gateway.inspection
}

function definedFilters(filters: object): Record<string, unknown> {
  return Object.fromEntries(Object.entries(filters).flatMap(([key, value]) =>
    value === undefined ? [] : [[key, value instanceof Date ? value.toISOString() : value]]))
}

/** Cross-school list for platform operators holding `notification_log.read`. Contacts are always masked. */
export async function listPlatformNotificationDeliveries(deps: PlatformInspectionDeps, input: NotificationDeliveryListFilters & { schoolId?: string }) {
  const repositories = repositoriesOf(deps, ['messageDeliveries', 'platformUsers'])
  const user = await new PlatformPolicies(deps.actor, repositories.platformUsers).readNotificationLog()
  const inspection = requireInspection(deps.notificationGateway)
  const { schoolId, ...filters } = input
  const result = await listInspectedDeliveries({ deliveries: repositories.messageDeliveries, inspection, revealsContact: async () => false, schoolId }, filters)
  await inspection.recordInspectionRead({
    id: randomUUID(),
    schoolId,
    operation: 'list',
    actorId: user.id,
    actorKind: 'platform',
    subjectId: user.subjectId,
    filters: definedFilters(input),
    resultCount: result.items.length,
    readAt: new Date(),
  })
  return result
}

export async function getPlatformNotificationDeliveryInspection(deps: PlatformInspectionDeps, input: { deliveryId: string, schoolId?: string }) {
  const repositories = repositoriesOf(deps, ['messageDeliveries', 'platformUsers'])
  const user = await new PlatformPolicies(deps.actor, repositories.platformUsers).readNotificationLog()
  const inspection = requireInspection(deps.notificationGateway)
  const result = await inspectDelivery({ deliveries: repositories.messageDeliveries, inspection, revealsContact: async () => false, schoolId: input.schoolId }, input.deliveryId)
  await inspection.recordInspectionRead({
    id: randomUUID(),
    schoolId: result.delivery.schoolId,
    deliveryId: result.delivery.id,
    operation: 'detail',
    actorId: user.id,
    actorKind: 'platform',
    subjectId: user.subjectId,
    resultCount: 1,
    readAt: new Date(),
  })
  return result
}

/** Count each delivery once per outcome, exactly as the inspection filters do. */
export async function deliveryTrend(deps: PlatformInspectionDeps, days: 7 | 30) {
  const user = await new PlatformPolicies(deps.actor, deps.repositories.platformUsers).readNotificationLog()
  const inspection = requireInspection(deps.notificationGateway)
  const to = new Date()
  const dayMs = 86_400_000
  const from = new Date((Math.floor(to.getTime() / dayMs) + 1 - days) * dayMs)
  const daily = Array.from({ length: days }, (_, i) => ({
    date: new Date(from.getTime() + i * dayMs).toISOString().slice(0, 10),
    total: 0,
    failed: 0,
    uncertain: 0,
    summaryOnly: 0,
  }))
  let offset: number | undefined = 0
  let total = 0
  do {
    const result = await listInspectedDeliveries({ deliveries: deps.repositories.messageDeliveries, inspection, revealsContact: async () => false }, { from, to, limit: 200, offset })
    for (const row of result.items) {
      const day = daily[Math.floor((Date.parse(row.createdAt) - from.getTime()) / dayMs)]!
      total++
      day.total++
      if (row.detail === 'summary_only')
        day.summaryOnly++
      if (row.channels.some(c => c.confirmation === 'failed'))
        day.failed++
      if (row.channels.some(c => c.confirmation === 'uncertain'))
        day.uncertain++
    }
    offset = result.nextOffset
  } while (offset !== undefined)
  await inspection.recordInspectionRead({ id: randomUUID(), operation: 'list', actorId: user.id, actorKind: 'platform', subjectId: user.subjectId, filters: definedFilters({ from, to, aggregate: 'daily' }), resultCount: total, readAt: to })
  return { from: from.toISOString(), to: to.toISOString(), daily }
}
