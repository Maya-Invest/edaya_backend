import type { CalendarEvent } from '@edaya/core'
import type { CronJobResult, SchoolCronJobContext } from '../cron-job-context'
import { CalendarEventKind } from '@edaya/core'
import { resolveCalendarEventRecipients } from '../../notifications/delivery/recipient-resolvers'
import { enqueueTemplatedNotification } from '../../notifications/templates/enqueue-templated-notification'
import { resolveSchoolName } from '../../notifications/templates/resolve-school-name'
import {
  CALENDAR_EVENT_REMINDER_EVENT_KEY,
  calendarEventReminderDeliverAfter,
  calendarEventReminderIdempotencyKey,
} from '../../notifications/triggers/calendar-event-reminder'
import { repositoriesOf } from '../../shared/repositories'
import { isInJobNotificationWindow } from '../due-window'

export async function scanCalendarEventReminders(
  context: SchoolCronJobContext,
): Promise<CronJobResult> {
  const repositories = repositoriesOf(context.service.baseService, ['classGroups', 'enrollments', 'guardianLinks', 'guardians', 'schools', 'students'])
  const events = await context.service.baseService.entities.calendarEvents.list({})
  let processed = 0
  let skipped = 0

  for (const event of events) {
    if (!shouldNotifyCalendarEventReminder(event, context.asOf)) {
      skipped += 1
      continue
    }

    if (event.schoolId !== context.actor.schoolId) {
      skipped += 1
      continue
    }

    const recipients = await resolveCalendarEventRecipients(
      repositories,
      event,
    )
    if (recipients.length === 0) {
      skipped += 1
      continue
    }

    const schoolName = await resolveSchoolName(
      repositories,
      event.schoolId,
    )
    await enqueueTemplatedNotification(context.service.baseService, {
      idempotencyKey: calendarEventReminderIdempotencyKey(event.id),
      schoolId: event.schoolId,
      kind: 'job',
      eventKey: CALENDAR_EVENT_REMINDER_EVENT_KEY,
      templateKey: CALENDAR_EVENT_REMINDER_EVENT_KEY,
      variables: {
        schoolName,
        eventTitle: event.title,
        startDate: event.startDate.toISOString().slice(0, 10),
      },
      recipients,
      deliverAfter: calendarEventReminderDeliverAfter(event.startDate),
      metadata: {
        calendarEventId: event.id,
        scopeKind: event.scopeKind,
        scopeId: event.scopeId ?? '',
      },
    })
    processed += 1
  }

  return { processed, skipped }
}

function shouldNotifyCalendarEventReminder(event: CalendarEvent, asOf: Date): boolean {
  if (event.kind !== CalendarEventKind.Event) {
    return false
  }
  if (event.endDate.getTime() < asOf.getTime()) {
    return false
  }
  return isInJobNotificationWindow(
    calendarEventReminderDeliverAfter(event.startDate),
    event.startDate,
    asOf,
  )
}
