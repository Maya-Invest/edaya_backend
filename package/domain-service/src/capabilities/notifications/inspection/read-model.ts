import type {
  BaseRepositoryInterface,
  MessageDelivery,
  MessageDeliveryRecipientKind,
  NotificationChannelTrail,
  NotificationDeliveryTrail,
  NotificationInspectionPort,
  QueryOptions,
} from '@edaya/core'
import type { NotificationConfirmationLevel, NotificationInspectionChannel } from './confirmation'
import { denyResourceAccess } from '@edaya/authorization'
import { maskInvitationContact } from '@edaya/core'
import { confirmChannel, inspectionChannel } from './confirmation'

export interface NotificationDeliveryListFilters {
  eventKey?: string
  announcementId?: string
  channel?: NotificationInspectionChannel
  outcome?: NotificationConfirmationLevel
  recipientKind?: MessageDeliveryRecipientKind
  recipientId?: string
  sourceKey?: string
  from?: Date
  to?: Date
  limit?: number
  offset?: number
}

export interface InspectionContext {
  /** Already constrained by policy (one school for school actors). */
  deliveries: BaseRepositoryInterface<MessageDelivery>
  inspection?: NotificationInspectionPort
  revealsContact: (delivery: MessageDelivery) => Promise<boolean>
  /** Extra caller filter, e.g. a platform operator narrowing to one school. */
  schoolId?: string
}

export const DEFAULT_INSPECTION_PAGE = 50
export const MAX_INSPECTION_PAGE = 200
const SCAN_BATCH = 200
const MAX_SCAN = 2000

export const SUMMARY_ONLY_NOTICE = 'Attempt detail is no longer stored (it is deleted with the notification job). Only the delivery summary is available.'
export const INSPECTION_UNAVAILABLE_NOTICE = 'Delivery attempt detail is not available from this notification adapter. Only the delivery summary is available.'

function mask(value: string | undefined, reveal: boolean): string | undefined {
  if (!value)
    return undefined
  return reveal ? value : maskInvitationContact(value)
}

function iso(value: Date | undefined): string | undefined {
  return value?.toISOString()
}

function summary(delivery: MessageDelivery) {
  return {
    id: delivery.id,
    schoolId: delivery.schoolId,
    eventKey: delivery.eventKey ?? (delivery.announcementId ? 'announcement.published' : undefined),
    announcementId: delivery.announcementId,
    sourceKey: delivery.sourceKey,
    recipientKind: delivery.recipientKind,
    recipientId: delivery.recipientId,
    title: delivery.title,
    status: delivery.status,
    providerMessageId: delivery.providerMessageId,
    failureReason: delivery.failureReason,
    sentAt: iso(delivery.sentAt),
    readAt: iso(delivery.readAt),
    createdAt: delivery.createdAt.toISOString(),
    updatedAt: delivery.updatedAt.toISOString(),
  }
}

function channelsFor(delivery: MessageDelivery, trail: NotificationDeliveryTrail | undefined): NotificationChannelTrail[] {
  return trail?.channels.filter(channel => channel.subjectId === delivery.subjectId) ?? []
}

function channelOutcome(trail: NotificationChannelTrail) {
  const confirmation = confirmChannel(trail)
  return {
    channel: inspectionChannel(trail),
    method: trail.method ?? (trail.channel.startsWith('push') ? 'push' : trail.channel === 'email' ? 'email' : undefined),
    confirmation: confirmation.level,
    failureCode: confirmation.failureCode,
    skipReason: confirmation.skipReason,
  }
}

function listRow(delivery: MessageDelivery, trail: NotificationDeliveryTrail | undefined, inspectable: boolean) {
  return {
    ...summary(delivery),
    detail: trail ? 'full' as const : 'summary_only' as const,
    ...(trail ? {} : { notice: inspectable ? SUMMARY_ONLY_NOTICE : INSPECTION_UNAVAILABLE_NOTICE }),
    channels: channelsFor(delivery, trail).map(channelOutcome),
  }
}

export type NotificationDeliveryListRow = ReturnType<typeof listRow>

async function trailsFor(context: InspectionContext, deliveries: readonly MessageDelivery[]) {
  const trails = context.inspection
    ? await context.inspection.readDeliveryTrails(deliveries.map(delivery => ({ schoolId: delivery.schoolId, deliveryId: delivery.id })))
    : []
  return new Map(trails.map(trail => [`${trail.schoolId}\u0000${trail.deliveryId}`, trail]))
}

function trailOf(trails: Map<string, NotificationDeliveryTrail>, delivery: MessageDelivery) {
  return trails.get(`${delivery.schoolId}\u0000${delivery.id}`)
}

export async function listInspectedDeliveries(context: InspectionContext, filters: NotificationDeliveryListFilters) {
  const limit = Math.min(Math.max(1, Math.trunc(filters.limit ?? DEFAULT_INSPECTION_PAGE)), MAX_INSPECTION_PAGE)
  const createdAt = filters.from || filters.to
    ? { ...(filters.from ? { $gte: filters.from } : {}), ...(filters.to ? { $lte: filters.to } : {}) }
    : undefined
  const query: QueryOptions<MessageDelivery> = {
    ...(context.schoolId ? { schoolId: context.schoolId } : {}),
    ...(filters.eventKey ? { eventKey: filters.eventKey } : {}),
    ...(filters.announcementId ? { announcementId: filters.announcementId } : {}),
    ...(filters.recipientKind ? { recipientKind: filters.recipientKind } : {}),
    ...(filters.recipientId ? { recipientId: filters.recipientId } : {}),
    ...(filters.sourceKey ? { sourceKey: filters.sourceKey } : {}),
    ...(createdAt ? { createdAt } : {}),
    $orderBy: [{ field: 'createdAt', direction: 'desc' }, { field: 'id', direction: 'desc' }],
  } as QueryOptions<MessageDelivery>
  const postFilter = Boolean(filters.channel || filters.outcome)
  const matches = (row: NotificationDeliveryListRow) => row.channels.some(channel =>
    (!filters.channel || channel.channel === filters.channel) && (!filters.outcome || channel.confirmation === filters.outcome))

  const items: NotificationDeliveryListRow[] = []
  let offset = Math.max(0, Math.trunc(filters.offset ?? 0))
  let exhausted = false
  const scanLimit = offset + MAX_SCAN
  while (items.length < limit && offset < scanLimit) {
    // Channel and outcome are computed from the adapter rows, so they filter after the policy-scoped page.
    const batchSize = postFilter ? SCAN_BATCH : limit - items.length
    const page = await context.deliveries.list({ ...query, $limit: batchSize, $offset: offset })
    const trails = await trailsFor(context, page)
    let consumed = 0
    for (const delivery of page) {
      consumed += 1
      const row = listRow(delivery, trailOf(trails, delivery), Boolean(context.inspection))
      if (!postFilter || matches(row))
        items.push(row)
      if (items.length >= limit)
        break
    }
    offset += consumed
    if (page.length < batchSize) {
      exhausted = consumed === page.length
      break
    }
  }
  return { items, ...(exhausted ? {} : { nextOffset: offset }) }
}

export async function inspectDelivery(context: InspectionContext, deliveryId: string) {
  const delivery = await context.deliveries.findById(deliveryId)
  if (!delivery || (context.schoolId && delivery.schoolId !== context.schoolId))
    denyResourceAccess()
  const trail = trailOf(await trailsFor(context, [delivery]), delivery)
  const reveal = await context.revealsContact(delivery)
  if (!trail) {
    return {
      delivery: summary(delivery),
      detail: 'summary_only' as const,
      notice: context.inspection ? SUMMARY_ONLY_NOTICE : INSPECTION_UNAVAILABLE_NOTICE,
      contactsMasked: !reveal,
      channels: [],
    }
  }
  return {
    delivery: summary(delivery),
    detail: 'full' as const,
    contactsMasked: !reveal,
    job: { status: trail.jobStatus, failureReason: trail.jobFailureReason, createdAt: trail.createdAt.toISOString(), updatedAt: trail.updatedAt.toISOString() },
    snapshot: {
      // Stored today: one rendered copy per job. Language is recorded only when the job carries it.
      language: trail.locale,
      content: {
        push: { title: trail.content.title, body: trail.content.body },
        email: { subject: trail.content.emailSubject ?? trail.content.title, body: trail.content.emailBody ?? trail.content.body },
        sms: { body: trail.content.smsBody ?? trail.content.body },
      },
      whatsapp: { mappingVersion: undefined, parameters: trail.templateVariables ?? {} },
    },
    channels: channelsFor(delivery, trail).map((channel) => {
      const outcome = channelOutcome(channel)
      return {
        ...outcome,
        adapterChannel: channel.channel.startsWith('push:') ? 'push' : channel.channel,
        status: channel.status,
        destination: mask(channel.destination ?? channel.attempts.at(-1)?.destination, reveal),
        providerMessageId: channel.providerMessageId,
        uncertain: outcome.confirmation === 'uncertain',
        attempts: channel.attempts.map(attempt => ({
          attemptId: attempt.attemptId,
          method: attempt.method,
          destination: mask(attempt.destination, reveal),
          status: attempt.status,
          accepted: attempt.status === 'sent' || attempt.status === 'read',
          uncertain: attempt.status === 'sending' || attempt.status === 'uncertain',
          providerMessageId: attempt.providerMessageId,
          failureCode: attempt.status === 'sent' || attempt.status === 'read' ? undefined : attempt.reason,
          createdAt: attempt.createdAt.toISOString(),
          updatedAt: attempt.updatedAt.toISOString(),
          receipts: attempt.receipts.map(receipt => ({
            status: receipt.status,
            destination: mask(receipt.destination, reveal),
            providerMessageId: receipt.providerMessageId,
            occurredAt: receipt.occurredAt.toISOString(),
          })),
        })),
      }
    }),
  }
}

export type NotificationDeliveryInspection = Awaited<ReturnType<typeof inspectDelivery>>
