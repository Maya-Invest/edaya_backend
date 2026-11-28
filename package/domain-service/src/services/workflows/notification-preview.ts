import type { AdapterPreview, BusinessMessage, InvitationMessage, NotificationAvailability, NotificationPreviewChannel, SchoolNotificationTemplateCatalog } from '@edaya/core'
import type { EventNotificationTemplateKey, NotificationLocale } from '@edaya/notification-templates'
import type { BaseSchoolService } from '../base-school-service'
import { AccountInvitationKind, AttendanceStatus, BusinessRuleViolationError, IncidentKind } from '@edaya/core'
import { invitationTemplate, isEventNotificationTemplateKey, renderSchoolEvent, renderTemplateString } from '@edaya/notification-templates'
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
} from '../../capabilities/notifications/templates/format-notification-variables'
import { resolveSchoolContext } from '../../capabilities/notifications/templates/resolve-school-context'
import { BaseServiceWorkflow } from './base-service-workflow'

export const NOTIFICATION_PREVIEW_CHANNELS = ['inbox', 'email', 'push', 'sms', 'whatsapp'] as const satisfies readonly NotificationPreviewChannel[]
export type NotificationPreviewEvent = EventNotificationTemplateKey | 'account_invitation'

export interface NotificationTemplatePreviewInput {
  event: NotificationPreviewEvent
  channel: NotificationPreviewChannel
  locale: NotificationLocale
}

export type NotificationTemplatePreview = { event: NotificationPreviewEvent, channel: NotificationPreviewChannel, locale: NotificationLocale } & AdapterPreview

export interface SchoolNotificationConfiguration {
  settings: SchoolNotificationTemplateCatalog & { schoolId: string, updatedAt?: string }
  /** `undefined` when this runtime has no notification adapters. */
  availability?: NotificationAvailability
}

/** Fixed sample time used by every preview, so previews are stable. */
const SAMPLE_AT = new Date('2026-11-05T08:30:00Z')
const SAMPLE_END = new Date('2026-11-05T09:30:00Z')
const SAMPLE_INVITE_URL = 'https://app.edaya.example/invite/guardian/sample'

/** Fixed sample values, formatted for one language like a real delivery. */
function sampleVariables(key: NotificationPreviewEvent, locale: NotificationLocale, schoolName: string, timeZone: string): Record<string, string> {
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
    case 'family_feedback.opened': return { ...common, closesAtLabel: '2026-11-20', targetCount: '8' }
    case 'family_feedback.reminder': return { ...common, closesAtLabel: '2026-11-20', pendingCount: '3' }
    case 'family_feedback.published': return { ...common, targetCount: '8' }
    case 'family_feedback.purge_reminder': return { ...common, purgeAtLabel: '2026-12-01' }
    case 'account_invitation': return { schoolName, inviteeName: 'Moussa Diallo', inviteUrl: '{{inviteUrl}}', expiresAt: formatNotificationDate(SAMPLE_END, timeZone, locale), actorKind: AccountInvitationKind.Guardian }
  }
}

/** School notification settings with adapter availability, and read-only channel previews. */
export class NotificationPreviewWorkflow extends BaseServiceWorkflow {
  constructor(base: BaseSchoolService) {
    super(base)
  }

  async getSchoolNotificationConfiguration(): Promise<SchoolNotificationConfiguration> {
    await this.baseService.access.school.assertManageLifecycle()
    const schoolId = this.baseService.actor.schoolId
    const settings = await this.baseService.templateService.resolveTemplateDocument(schoolId)
    const stored = await this.baseService.repositories.schoolNotificationTemplates.findById(schoolId)
    const availability = await this.baseService.notificationGateway.messaging?.availability()
    return { settings: { ...settings, schoolId, ...(stored ? { updatedAt: stored.updatedAt.toISOString() } : {}) }, ...(availability ? { availability } : {}) }
  }

  /** Renders sample values through the adapter that would send this channel. Saves nothing and creates no delivery. */
  async getNotificationTemplatePreview(input: NotificationTemplatePreviewInput): Promise<NotificationTemplatePreview> {
    await this.baseService.access.school.assertManageLifecycle()
    const schoolId = this.baseService.actor.schoolId
    const { schoolName, timeZone } = await resolveSchoolContext(this.baseService.repositories, schoolId)
    const variables = sampleVariables(input.event, input.locale, schoolName, timeZone)
    const result = (preview: AdapterPreview): NotificationTemplatePreview => ({ event: input.event, channel: input.channel, locale: input.locale, ...preview })

    if (input.event === 'account_invitation') {
      if (input.channel === 'inbox' || input.channel === 'push')
        return result({ available: false, reason: 'CHANNEL_NOT_USED_FOR_INVITATIONS' })
      const template = invitationTemplate(input.locale)
      const { inviteeName = '', expiresAt = '' } = variables
      const message: InvitationMessage = {
        attemptId: 'preview',
        invitationId: 'preview',
        destination: input.channel === 'email' ? 'preview@example.invalid' : '+2250700000000',
        locale: input.locale,
        schoolName,
        inviteeName,
        actorKind: AccountInvitationKind.Guardian,
        invitationToken: 'sample',
        inviteUrl: SAMPLE_INVITE_URL,
        expiresAt,
        subject: renderTemplateString(template.emailSubject, variables),
        body: renderTemplateString(input.channel === 'email' ? template.emailHtml : template.smsBody, variables),
      }
      return result(await this.messaging().preview({ purpose: 'invitation', channel: input.channel, message }))
    }

    if (!isEventNotificationTemplateKey(input.event))
      throw new BusinessRuleViolationError('NOTIFICATION_EVENT_NOT_FOUND', `Unknown notification event ${input.event}`)
    const rendered = renderSchoolEvent(input.event, input.locale, variables)
    if (input.channel === 'inbox')
      return result({ available: true, content: { title: rendered.title, text: rendered.body } })
    const message: BusinessMessage = {
      attemptId: 'preview',
      deliveryId: 'preview',
      destination: input.channel === 'email' ? 'preview@example.invalid' : input.channel === 'push' ? 'preview-device' : '+2250700000000',
      locale: input.locale,
      eventKey: input.event,
      variables,
      subject: input.channel === 'email' ? rendered.emailSubject : rendered.title,
      body: input.channel === 'email' ? rendered.emailHtml : input.channel === 'push' ? rendered.body : rendered.smsBody,
      ...(input.channel === 'email' ? { plainText: rendered.body } : {}),
    }
    return result(await this.messaging().preview({ purpose: 'business', channel: input.channel, message }))
  }

  private messaging() {
    const port = this.baseService.notificationGateway.messaging
    if (!port)
      throw new BusinessRuleViolationError('NOTIFICATION_ADAPTERS_UNAVAILABLE', 'Notification adapters are not configured in this environment')
    return port
  }
}
