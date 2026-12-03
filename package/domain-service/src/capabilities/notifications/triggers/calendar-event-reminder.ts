import type { CalendarEvent } from '@edaya/core'
import type { NotificationLocale } from '@edaya/notification-templates'
import type { NotificationTriggerRegistration } from '../notification-trigger-registry'
import { CALENDAR_EVENT_REMINDER_EVENT_KEY, CALENDAR_EVENT_REMINDER_LEAD_HOURS, CalendarEventKind } from '@edaya/core'
import { repositoriesOf } from '../../shared/repositories'
import { resolveCalendarEventRecipients } from '../delivery/recipient-resolvers'
import {
  formatNotificationDate,
  formatNotificationDateRange,
} from '../templates/format-notification-variables'
import { renderNotificationEnqueueContent } from '../templates/render-enqueue-content'
import { resolveCalendarEventScopeLabel } from '../templates/resolve-notification-labels'
import { resolveSchoolContext } from '../templates/resolve-school-context'

export { CALENDAR_EVENT_REMINDER_EVENT_KEY, CALENDAR_EVENT_REMINDER_LEAD_HOURS } from '@edaya/core'

export function calendarEventReminderIdempotencyKey(eventId: string): string {
  return `${CALENDAR_EVENT_REMINDER_EVENT_KEY}:${eventId}`
}

export function calendarEventReminderDeliverAfter(startDate: Date): Date {
  const deliverAfter = new Date(startDate)
  deliverAfter.setUTCHours(deliverAfter.getUTCHours() - CALENDAR_EVENT_REMINDER_LEAD_HOURS)
  return deliverAfter
}

/** Reminder values in each recipient language; shared by the trigger and the scheduled scan. */
export async function calendarEventReminderVariables(
  repositories: Parameters<typeof resolveCalendarEventScopeLabel>[0] & Parameters<typeof resolveSchoolContext>[0],
  entity: CalendarEvent,
): Promise<(locale: NotificationLocale) => Record<string, string>> {
  const { schoolName, timeZone } = await resolveSchoolContext(repositories, entity.schoolId)
  const scopeLabels = { fr: await resolveCalendarEventScopeLabel(repositories, entity, 'fr'), en: await resolveCalendarEventScopeLabel(repositories, entity, 'en') }
  return locale => ({
    schoolName,
    eventTitle: entity.title,
    startDate: formatNotificationDate(entity.startDate, timeZone, locale),
    endDate: formatNotificationDate(entity.endDate, timeZone, locale),
    dateRange: formatNotificationDateRange(entity.startDate, entity.endDate, timeZone, locale),
    scopeLabel: scopeLabels[locale],
  })
}

export function calendarEventReminderPredicate(
  entity: CalendarEvent,
  existing: CalendarEvent | undefined,
): boolean {
  if (entity.kind !== CalendarEventKind.Event) {
    return false
  }
  if (!existing) {
    return true
  }
  return entity.startDate.getTime() !== existing.startDate.getTime()
    || entity.endDate.getTime() !== existing.endDate.getTime()
    || entity.kind !== existing.kind
    || entity.scopeKind !== existing.scopeKind
    || entity.scopeId !== existing.scopeId
}

export const calendarEventReminderTrigger: NotificationTriggerRegistration<CalendarEvent> = {
  entityKey: 'calendarEvents',
  predicate: calendarEventReminderPredicate,
  resolver: async (entity, existing, context) => {
    const repositories = repositoriesOf(context, ['classGroups', 'enrollments', 'gradeLevels', 'guardianLinks', 'guardians', 'schools', 'students'])
    const idempotencyKey = calendarEventReminderIdempotencyKey(entity.id)

    if (entity.kind !== CalendarEventKind.Event) {
      await context.notificationGateway.cancel(idempotencyKey, context.actor.schoolId)
      return null
    }

    if (entity.schoolId !== context.actor.schoolId) {
      return null
    }

    if (entity.endDate.getTime() < Date.now()) {
      await context.notificationGateway.cancel(idempotencyKey, context.actor.schoolId)
      return null
    }

    if (
      existing
      && existing.startDate.getTime() === entity.startDate.getTime()
      && existing.endDate.getTime() === entity.endDate.getTime()
      && existing.kind === entity.kind
      && existing.scopeKind === entity.scopeKind
      && existing.scopeId === entity.scopeId
    ) {
      return null
    }

    const recipients = await resolveCalendarEventRecipients(repositories, entity)
    if (recipients.length === 0) {
      return null
    }

    const content = await renderNotificationEnqueueContent(context.templateService, {
      schoolId: entity.schoolId,
      templateKey: CALENDAR_EVENT_REMINDER_EVENT_KEY,
      variables: await calendarEventReminderVariables(repositories, entity),
    })

    return {
      idempotencyKey,
      schoolId: entity.schoolId,
      kind: 'job',
      eventKey: CALENDAR_EVENT_REMINDER_EVENT_KEY,
      ...content,
      recipients,
      deliverAfter: calendarEventReminderDeliverAfter(entity.startDate),
      metadata: {
        calendarEventId: entity.id,
        scopeKind: entity.scopeKind,
        scopeId: entity.scopeId ?? '',
      },
    }
  },
}
