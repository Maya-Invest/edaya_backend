import type { AnnouncementPriority, AttendanceStatus, IncidentKind } from '@edaya/core'
import type { NotificationLocale } from '@edaya/notification-templates'
import {
  formatNotificationDate as formatCatalogDate,
  formatNotificationTime as formatCatalogTime,
  formatNotificationDueAt,
  NOTIFICATION_LABELS,
} from '@edaya/notification-templates'

/**
 * Each formatter takes the recipient language. Without one they keep the historical output
 * (French dates, English labels) for callers that have not been localized.
 */
const DATE_LOCALE: NotificationLocale = 'fr'
const LABEL_LOCALE: NotificationLocale = 'en'

export function formatNotificationDate(date: Date, timeZone: string, locale: NotificationLocale = DATE_LOCALE): string {
  return formatCatalogDate(date, timeZone, locale)
}

export function formatNotificationTime(date: Date, timeZone: string, locale: NotificationLocale = DATE_LOCALE): string {
  return formatCatalogTime(date, timeZone, locale)
}

export function formatNotificationTimeRange(
  startsAt: Date,
  endsAt: Date,
  timeZone: string,
  locale: NotificationLocale = DATE_LOCALE,
): string {
  return `${formatNotificationTime(startsAt, timeZone, locale)}–${formatNotificationTime(endsAt, timeZone, locale)}`
}

function sameCalendarDayInTimeZone(a: Date, b: Date, timeZone: string): boolean {
  return formatNotificationDate(a, timeZone, 'en') === formatNotificationDate(b, timeZone, 'en')
}

export function formatNotificationDateRange(
  startDate: Date,
  endDate: Date,
  timeZone: string,
  locale: NotificationLocale = DATE_LOCALE,
): string {
  const startLabel = formatNotificationDate(startDate, timeZone, locale)
  if (sameCalendarDayInTimeZone(startDate, endDate, timeZone)) {
    return startLabel
  }
  return `${startLabel} – ${formatNotificationDate(endDate, timeZone, locale)}`
}

export function formatNotificationDueLabel(dueAt: Date, timeZone: string, locale?: NotificationLocale): string {
  const date = formatNotificationDate(dueAt, timeZone, locale ?? DATE_LOCALE)
  const isDateOnly = dueAt.getUTCHours() === 0
    && dueAt.getUTCMinutes() === 0
    && dueAt.getUTCSeconds() === 0
    && dueAt.getUTCMilliseconds() === 0
  if (isDateOnly) {
    return date
  }
  return formatNotificationDueAt(date, formatNotificationTime(dueAt, timeZone, locale ?? DATE_LOCALE), locale ?? LABEL_LOCALE)
}

export function truncateNotificationText(text: string, maxLength = 160): string {
  const trimmed = text.trim()
  if (trimmed.length <= maxLength) {
    return trimmed
  }

  const slice = trimmed.slice(0, maxLength - 1)
  const lastSpace = slice.lastIndexOf(' ')
  const shortened = lastSpace > maxLength * 0.6 ? slice.slice(0, lastSpace) : slice
  return `${shortened}…`
}

export function labelAttendanceStatus(status: AttendanceStatus, locale: NotificationLocale = LABEL_LOCALE): string {
  return NOTIFICATION_LABELS.attendanceStatus[status][locale]
}

export function labelIncidentKind(kind: IncidentKind, locale: NotificationLocale = LABEL_LOCALE): string {
  return NOTIFICATION_LABELS.incidentKind[kind][locale]
}

export function labelAnnouncementPriority(priority: AnnouncementPriority, locale: NotificationLocale = LABEL_LOCALE): string {
  return NOTIFICATION_LABELS.announcementPriority[priority][locale]
}

/** Label for a calendar event scoped to the whole school. */
export function labelWholeSchool(locale: NotificationLocale = LABEL_LOCALE): string {
  return NOTIFICATION_LABELS.wholeSchool[locale]
}

/** Fallback when a school has no name on record. */
export function labelSchoolFallback(locale: NotificationLocale = LABEL_LOCALE): string {
  return NOTIFICATION_LABELS.schoolFallback[locale]
}

export function formatPersonName(firstName: string, lastName: string): string {
  return `${firstName} ${lastName}`.trim()
}

export function formatScoreDisplay(score: number | undefined, maxScore: number, locale: NotificationLocale = LABEL_LOCALE): string {
  if (score === undefined) {
    return NOTIFICATION_LABELS.scoreRecorded[locale]
  }
  return `${score}/${maxScore}`
}
