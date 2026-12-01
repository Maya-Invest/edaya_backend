import type { AdapterPreview, BusinessMessage, InvitationMessage, NotificationAvailability, NotificationPreviewChannel, SchoolNotificationTemplateCatalog } from '@edaya/core'
import type { NotificationLocale } from '@edaya/notification-templates'
import type { BaseSchoolService } from '../../services/base-school-service'
import type { NotificationTemplatesWorkflowRepositories } from '../../services/runtime/workflow-repository-catalog'
import type { NotificationPreviewEvent } from './templates/sample-variables'
import { AccountInvitationKind, BusinessRuleViolationError } from '@edaya/core'
import { invitationTemplate, isEventNotificationTemplateKey, renderSchoolEvent, renderTemplateString } from '@edaya/notification-templates'
import { pickWorkflowRepositories } from '../../services/runtime/workflow-repository-catalog'
import { BaseServiceWorkflow } from '../shared/base-service-workflow'
import { resolveSchoolContext } from './templates/resolve-school-context'
import { SAMPLE_INVITE_URL, sampleVariables } from './templates/sample-variables'

export const NOTIFICATION_PREVIEW_CHANNELS = ['inbox', 'email', 'push', 'sms', 'whatsapp'] as const satisfies readonly NotificationPreviewChannel[]
export type { NotificationPreviewEvent } from './templates/sample-variables'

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

/** School notification settings with adapter availability, and read-only channel previews. */
export class NotificationPreviewWorkflow extends BaseServiceWorkflow {
  private readonly repositories: NotificationTemplatesWorkflowRepositories

  constructor(base: BaseSchoolService) {
    super(base)
    this.repositories = pickWorkflowRepositories('notificationTemplates', base.repositories)
  }

  async getSchoolNotificationConfiguration(): Promise<SchoolNotificationConfiguration> {
    await this.baseService.access.school.assertManageLifecycle()
    const schoolId = this.baseService.actor.schoolId
    const settings = await this.baseService.templateService.resolveTemplateDocument(schoolId)
    const stored = await this.repositories.schoolNotificationTemplates.findById(schoolId)
    const availability = await this.baseService.notificationGateway.messaging?.availability()
    return { settings: { ...settings, schoolId, ...(stored ? { updatedAt: stored.updatedAt.toISOString() } : {}) }, ...(availability ? { availability } : {}) }
  }

  /** Renders sample values through the adapter that would send this channel. Saves nothing and creates no delivery. */
  async getNotificationTemplatePreview(input: NotificationTemplatePreviewInput): Promise<NotificationTemplatePreview> {
    await this.baseService.access.school.assertManageLifecycle()
    const schoolId = this.baseService.actor.schoolId
    const { schoolName, timeZone } = await resolveSchoolContext(this.repositories, schoolId)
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
