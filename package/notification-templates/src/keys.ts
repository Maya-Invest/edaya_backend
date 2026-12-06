/** Configurable school business events. Schools switch channels per event; EDaya owns the wording. */
export const EVENT_NOTIFICATION_TEMPLATE_KEYS = [
  'announcement.published',
  'report_card.published',
  'attendance.recorded',
  'assessment.result_recorded',
  'incident.recorded',
  'assessment.due_soon',
  'calendar.event_reminder',
  'student_photo.approved',
  'student_photo.rejected',
  'family_feedback.opened',
  'family_feedback.reminder',
  'family_feedback.published',
  'family_feedback.purge_reminder',
] as const

export const ACCOUNT_INVITATION_TEMPLATE_KEY = 'account_invitation' as const

export const NOTIFICATION_TEMPLATE_KEYS = [
  ...EVENT_NOTIFICATION_TEMPLATE_KEYS,
  ACCOUNT_INVITATION_TEMPLATE_KEY,
] as const

export type EventNotificationTemplateKey = typeof EVENT_NOTIFICATION_TEMPLATE_KEYS[number]
export type NotificationTemplateKey = typeof NOTIFICATION_TEMPLATE_KEYS[number]

/** Named variables each school template may use. */
export const NOTIFICATION_TEMPLATE_VARIABLES = {
  'announcement.published': ['schoolName', 'announcementTitle', 'announcementBody', 'announcementBodyShort', 'priorityLabel'],
  'report_card.published': ['schoolName', 'studentName', 'periodName', 'classGroupName'],
  'attendance.recorded': ['schoolName', 'studentName', 'status', 'statusLabel', 'sessionTitle', 'sessionDate', 'sessionTime', 'sessionTimeRange', 'classGroupName'],
  'assessment.result_recorded': ['schoolName', 'studentName', 'assessmentTitle', 'subjectName', 'periodName', 'score', 'maxScore', 'scoreDisplay'],
  'incident.recorded': ['schoolName', 'studentName', 'incidentTitle', 'incidentDescription', 'incidentDate', 'incidentKindLabel'],
  'assessment.due_soon': ['schoolName', 'assessmentTitle', 'dueDate', 'dueDateLabel', 'classGroupName', 'subjectName'],
  'calendar.event_reminder': ['schoolName', 'eventTitle', 'startDate', 'endDate', 'dateRange', 'scopeLabel'],
  'student_photo.approved': ['schoolName', 'studentName'],
  'student_photo.rejected': ['schoolName', 'studentName', 'rejectionReason'],
  'family_feedback.opened': ['schoolName', 'campaignTitle', 'closesAtLabel', 'targetCount', 'feedbackUrl'],
  'family_feedback.reminder': ['schoolName', 'campaignTitle', 'closesAtLabel', 'pendingCount', 'feedbackUrl'],
  'family_feedback.published': ['schoolName', 'campaignTitle', 'targetCount'],
  'family_feedback.purge_reminder': ['schoolName', 'campaignTitle', 'purgeAtLabel'],
  'account_invitation': ['schoolName', 'inviteeName', 'inviteUrl', 'expiresAt', 'actorKind'],
} as const satisfies Record<NotificationTemplateKey, readonly string[]>
