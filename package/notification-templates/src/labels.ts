import type { Localized, NotificationLocale } from './locale'
import { INTL_LOCALES } from './locale'
import { renderTemplateString } from './render'

/** Platform labels substituted into notification variables. School-entered names are never translated. */
export const NOTIFICATION_LABELS = {
  attendanceStatus: {
    present: { fr: 'Présent', en: 'Present' },
    absent: { fr: 'Absent', en: 'Absent' },
    late: { fr: 'En retard', en: 'Late' },
  },
  incidentKind: {
    positive: { fr: 'Note positive', en: 'Positive note' },
    minor_infraction: { fr: 'Incident mineur', en: 'Minor incident' },
    major_infraction: { fr: 'Incident majeur', en: 'Major incident' },
    emergency: { fr: 'Urgence', en: 'Emergency' },
  },
  announcementPriority: {
    normal: { fr: '', en: '' },
    important: { fr: 'Important', en: 'Important' },
    urgent: { fr: 'Urgent', en: 'Urgent' },
  },
  wholeSchool: { fr: 'Toute l’école', en: 'Whole school' },
  scoreRecorded: { fr: 'Enregistrée', en: 'Recorded' },
  schoolFallback: { fr: 'École', en: 'School' },
  /** Due date with a time of day. */
  dueAt: { fr: '{{date}} à {{time}}', en: '{{date}} at {{time}}' },
} as const satisfies Record<string, Localized<string> | Record<string, Localized<string>>>

export type AttendanceStatusLabelKey = keyof typeof NOTIFICATION_LABELS.attendanceStatus
export type IncidentKindLabelKey = keyof typeof NOTIFICATION_LABELS.incidentKind
export type AnnouncementPriorityLabelKey = keyof typeof NOTIFICATION_LABELS.announcementPriority

export function formatNotificationDate(date: Date, timeZone: string, locale: NotificationLocale): string {
  return new Intl.DateTimeFormat(INTL_LOCALES[locale], { timeZone, weekday: 'short', day: 'numeric', month: 'short', year: 'numeric' }).format(date)
}

export function formatNotificationTime(date: Date, timeZone: string, locale: NotificationLocale): string {
  return new Intl.DateTimeFormat(INTL_LOCALES[locale], { timeZone, hour: '2-digit', minute: '2-digit' }).format(date)
}

export function formatNotificationDueAt(date: string, time: string, locale: NotificationLocale): string {
  return renderTemplateString(NOTIFICATION_LABELS.dueAt[locale], { date, time })
}
