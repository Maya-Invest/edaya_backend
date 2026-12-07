import type { SchoolNotificationTemplateCatalog } from '@edaya/core'
import type { NotificationLocale } from '@edaya/notification-templates'
import type { SchoolRepositories } from '../../../ports/school-repositories'
import type { EventNotificationTemplateEntry, InvitationNotificationTemplateEntry } from './document-schema'
import type { NotificationChannel, NotificationTemplateKey } from './keys'
import { ACCOUNT_INVITATION_TEMPLATE_KEY, BusinessRuleViolationError } from '@edaya/core'
import { invitationTemplate, isEventNotificationTemplateKey, renderSchoolEvent, renderTemplateString } from '@edaya/notification-templates'
import { buildDefaultNotificationTemplateDocument } from './defaults/manifest'
import { mergeNotificationTemplateCatalogs } from './merge-school-notification-templates'

export interface RenderNotificationTemplateInput {
  templateKey: NotificationTemplateKey
  channel: NotificationChannel
  locale: NotificationLocale
  variables: Readonly<Record<string, string>>
}

/** School notification settings plus rendering of platform wording. */
export class NotificationTemplateService {
  private cachedDefaultDocument?: SchoolNotificationTemplateCatalog

  constructor(
    private readonly repositories: Partial<Pick<SchoolRepositories, 'schoolNotificationTemplates'>>,
  ) {}

  /** Renders platform wording for one channel; it no longer depends on the school. */
  render(input: RenderNotificationTemplateInput): { subject?: string, title?: string, body: string } {
    if (input.templateKey === ACCOUNT_INVITATION_TEMPLATE_KEY) {
      const template = invitationTemplate(input.locale)
      if (input.channel === 'email')
        return { subject: renderTemplateString(template.emailSubject, input.variables), body: renderTemplateString(template.emailHtml, input.variables) }
      if (input.channel === 'sms')
        return { body: renderTemplateString(template.smsBody, input.variables) }
      throw new BusinessRuleViolationError('NOTIFICATION_TEMPLATE_CHANNEL_NOT_FOUND', `No ${input.channel} template for ${input.templateKey}`)
    }
    if (!isEventNotificationTemplateKey(input.templateKey))
      throw new BusinessRuleViolationError('NOTIFICATION_TEMPLATE_CHANNEL_NOT_FOUND', `No ${input.channel} template for ${input.templateKey}`)
    const rendered = renderSchoolEvent(input.templateKey, input.locale, input.variables)
    if (input.channel === 'email')
      return { subject: rendered.emailSubject, body: rendered.emailHtml }
    if (input.channel === 'in_app')
      return { title: rendered.title, subject: rendered.title, body: rendered.body }
    return { body: rendered.smsBody }
  }

  /** The school's notification settings, with defaults for anything not stored. */
  async resolveTemplateDocument(schoolId: string): Promise<SchoolNotificationTemplateCatalog> {
    const defaults = await this.getDefaultDocument()
    const repository = this.repositories.schoolNotificationTemplates
    const row = repository
      ? await repository.findById(schoolId)
      : undefined
    if (!row) {
      return defaults
    }

    return mergeNotificationTemplateCatalogs(defaults, row.catalog)
  }

  private async getDefaultDocument(): Promise<SchoolNotificationTemplateCatalog> {
    if (!this.cachedDefaultDocument) {
      this.cachedDefaultDocument = await buildDefaultNotificationTemplateDocument()
    }
    return this.cachedDefaultDocument
  }
}

export type { EventNotificationTemplateEntry, InvitationNotificationTemplateEntry }
