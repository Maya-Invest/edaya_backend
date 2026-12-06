import type { EventNotificationTemplateKey, NotificationLocale } from '@edaya/notification-templates'
import { AccountInvitationKind, AttendanceStatus, IncidentKind } from '@edaya/core'
import {
  formatNotificationDate,
  formatNotificationDateRange,
  formatNotificationDueLabel,
  formatNotificationTime,
  formatNotificationTimeRange,
  formatScoreDisplay,
  labelAttendanceStatus,
  labelIncidentKind,
  labelWholeSchool,
} from './format-notification-variables'

export type NotificationPreviewEvent = EventNotificationTemplateKey | 'account_invitation'

/** Fixed sample time used by every preview, so previews are stable. */
const SAMPLE_AT = new Date('2026-11-05T08:30:00Z')
const SAMPLE_CLOSES_AT = new Date('2026-11-20T12:00:00Z')
const SAMPLE_PURGE_AT = new Date('2026-12-01T12:00:00Z')
const SAMPLE_END = new Date('2026-11-05T09:30:00Z')
export const SAMPLE_INVITE_URL = 'https://app.edaya.example/invite/guardian/sample'
export const SAMPLE_FEEDBACK_URL = 'https://app.edaya.example/inbox/avis'

/** Fixed sample values, formatted for one language like a real delivery. */
export function sampleVariables(key: NotificationPreviewEvent, locale: NotificationLocale, schoolName: string, timeZone: string): Record<string, string> {
  const fr = locale === 'fr'
  const common = { schoolName, studentName: 'Awa Traoré', classGroupName: fr ? '6e A' : 'Year 7 A', subjectName: fr ? 'Mathématiques' : 'Mathematics', campaignTitle: fr ? 'Avis du trimestre 1' : 'Term 1 feedback' }
  switch (key) {
    case 'announcement.published': {
      const body = fr ? 'La réunion parents-professeurs aura lieu jeudi à 18 h.' : 'The parent-teacher meeting is on Thursday at 6 pm.'
      return { ...common, announcementTitle: fr ? 'Réunion parents-professeurs' : 'Parent-teacher meeting', announcementBody: body, announcementBodyShort: body, priorityLabel: '' }
    }
    case 'report_card.published': return { ...common, periodName: fr ? 'Trimestre 1' : 'Term 1' }
    case 'attendance.recorded': return { ...common, status: AttendanceStatus.Absent, statusLabel: labelAttendanceStatus(AttendanceStatus.Absent, locale), sessionTitle: common.subjectName, sessionDate: formatNotificationDate(SAMPLE_AT, timeZone, locale), sessionTime: formatNotificationTime(SAMPLE_AT, timeZone, locale), sessionTimeRange: formatNotificationTimeRange(SAMPLE_AT, SAMPLE_END, timeZone, locale) }
    case 'assessment.result_recorded': return { ...common, assessmentTitle: fr ? 'Contrôle chapitre 3' : 'Chapter 3 test', periodName: fr ? 'Trimestre 1' : 'Term 1', score: '14', maxScore: '20', scoreDisplay: formatScoreDisplay(14, 20, locale) }
    case 'incident.recorded': return { ...common, incidentTitle: fr ? 'Retard' : 'Late arrival', incidentDescription: fr ? 'Arrivée après la sonnerie.' : 'Arrived after the bell.', incidentDate: formatNotificationDate(SAMPLE_AT, timeZone, locale), incidentKindLabel: labelIncidentKind(IncidentKind.MinorInfraction, locale) }
    case 'assessment.due_soon': return { ...common, assessmentTitle: fr ? 'Exercices chapitre 5' : 'Chapter 5 exercises', dueDate: formatNotificationDueLabel(SAMPLE_AT, timeZone, locale), dueDateLabel: formatNotificationDueLabel(SAMPLE_AT, timeZone, locale) }
    case 'calendar.event_reminder': return { ...common, eventTitle: fr ? 'Sortie au musée' : 'Museum trip', startDate: formatNotificationDate(SAMPLE_AT, timeZone, locale), endDate: formatNotificationDate(SAMPLE_AT, timeZone, locale), dateRange: formatNotificationDateRange(SAMPLE_AT, SAMPLE_AT, timeZone, locale), scopeLabel: labelWholeSchool(locale) }
    case 'student_photo.approved': return common
    case 'student_photo.rejected': return { ...common, rejectionReason: fr ? 'Le visage n’est pas visible.' : 'The face is not visible.' }
    case 'family_feedback.opened': return { ...common, closesAtLabel: formatNotificationDate(SAMPLE_CLOSES_AT, timeZone, locale), targetCount: '8', feedbackUrl: SAMPLE_FEEDBACK_URL }
    case 'family_feedback.reminder': return { ...common, closesAtLabel: formatNotificationDate(SAMPLE_CLOSES_AT, timeZone, locale), pendingCount: '3', feedbackUrl: SAMPLE_FEEDBACK_URL }
    case 'family_feedback.published': return { ...common, targetCount: '8' }
    case 'family_feedback.purge_reminder': return { ...common, purgeAtLabel: formatNotificationDate(SAMPLE_PURGE_AT, timeZone, locale) }
    case 'account_invitation': return { schoolName, inviteeName: 'Moussa Diallo', inviteUrl: '{{inviteUrl}}', expiresAt: formatNotificationDate(SAMPLE_END, timeZone, locale), actorKind: AccountInvitationKind.Guardian }
  }
}
