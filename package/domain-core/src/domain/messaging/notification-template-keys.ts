import type { NotificationTemplateKey } from '@edaya/notification-templates'

/** Keys are owned by the platform template catalog; core keeps only the storage field mappings below. */
export {
  ACCOUNT_INVITATION_TEMPLATE_KEY,
  EVENT_NOTIFICATION_TEMPLATE_KEYS,
  type EventNotificationTemplateKey,
  NOTIFICATION_TEMPLATE_KEYS,
  type NotificationTemplateKey,
} from '@edaya/notification-templates'

export const NOTIFICATION_TEMPLATE_FIELDS = {
  'announcement.published': 'announcementPublished',
  'report_card.published': 'reportCardPublished',
  'attendance.recorded': 'attendanceRecorded',
  'assessment.result_recorded': 'assessmentResultRecorded',
  'incident.recorded': 'incidentRecorded',
  'assessment.due_soon': 'assessmentDueSoon',
  'calendar.event_reminder': 'calendarEventReminder',
  'student_photo.approved': 'studentPhotoApproved',
  'student_photo.rejected': 'studentPhotoRejected',
  'family_feedback.opened': 'familyFeedbackOpened',
  'family_feedback.reminder': 'familyFeedbackReminder',
  'family_feedback.published': 'familyFeedbackPublished',
  'family_feedback.purge_reminder': 'familyFeedbackPurgeReminder',
  'account_invitation': 'accountInvitation',
} as const satisfies Record<NotificationTemplateKey, string>

export type NotificationTemplateField = typeof NOTIFICATION_TEMPLATE_FIELDS[NotificationTemplateKey]

export const NOTIFICATION_TEMPLATE_SQL_COLUMNS = {
  'announcement.published': 'announcement_published',
  'report_card.published': 'report_card_published',
  'attendance.recorded': 'attendance_recorded',
  'assessment.result_recorded': 'assessment_result_recorded',
  'incident.recorded': 'incident_recorded',
  'assessment.due_soon': 'assessment_due_soon',
  'calendar.event_reminder': 'calendar_event_reminder',
  'student_photo.approved': 'student_photo_approved',
  'student_photo.rejected': 'student_photo_rejected',
  'family_feedback.opened': 'family_feedback_opened',
  'family_feedback.reminder': 'family_feedback_reminder',
  'family_feedback.published': 'family_feedback_published',
  'family_feedback.purge_reminder': 'family_feedback_purge_reminder',
  'account_invitation': 'account_invitation',
} as const satisfies Record<NotificationTemplateKey, string>
