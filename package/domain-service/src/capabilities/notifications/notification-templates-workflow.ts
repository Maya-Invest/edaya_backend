import type { SchoolNotificationTemplates } from '@edaya/core'
import type { BaseSchoolService } from '../../services/base-school-service'
import type { NotificationTemplatesWorkflowRepositories } from '../../services/runtime/workflow-repository-catalog'
import type { EventNotificationTemplateKey, NotificationTemplateKey } from './templates/keys'
import type { SchoolNotificationTemplateDocumentPatch } from './templates/merge-school-notification-templates'
import { BusinessRuleViolationError, SchoolNotificationTemplates as SchoolNotificationTemplatesEntity } from '@edaya/core'

import { pickWorkflowRepositories } from '../../services/runtime/workflow-repository-catalog'

import { BaseServiceWorkflow } from '../shared/base-service-workflow'
import { mergeSchoolNotificationTemplateDocument } from './templates/merge-school-notification-templates'

export interface UpdateSchoolNotificationTemplatesInput {
  schoolId: string
  phonePolicy?: SchoolNotificationTemplateDocumentPatch['phonePolicy']
  invitationSmsEnabled?: boolean
  templates?: SchoolNotificationTemplateDocumentPatch
  expectedUpdatedAt?: Date
}

export interface ResetSchoolNotificationTemplatesInput {
  schoolId: string
  templateKey?: NotificationTemplateKey
}

export interface NotificationEventChannels {
  email?: boolean
  push?: boolean
  phone?: boolean
}

export interface UpdateSchoolNotificationConfigurationInput {
  schoolId: string
  defaultLocale?: 'fr' | 'en'
  events?: Partial<Record<EventNotificationTemplateKey, NotificationEventChannels>>
  phonePolicy?: SchoolNotificationTemplateDocumentPatch['phonePolicy']
  invitationSmsEnabled?: boolean
  expectedUpdatedAt?: Date
}

/** Notification wording is owned by EDaya; schools edit only language, channels and phone methods. */
const TEMPLATES_REMOVED = 'NOTIFICATION_TEMPLATES_REMOVED'

export class NotificationTemplatesServiceWorkflow extends BaseServiceWorkflow {
  private readonly repositories: NotificationTemplatesWorkflowRepositories

  constructor(base: BaseSchoolService) {
    super(base)
    this.repositories = pickWorkflowRepositories('notificationTemplates', base.repositories)
  }

  /** @deprecated Kept for one release so cached clients fail clearly. */
  async updateSchoolNotificationTemplates(_input: UpdateSchoolNotificationTemplatesInput): Promise<SchoolNotificationTemplates> {
    throw new BusinessRuleViolationError(TEMPLATES_REMOVED, 'School notification templates were removed; use updateSchoolNotificationConfiguration')
  }

  /** @deprecated Kept for one release so cached clients fail clearly. */
  async resetSchoolNotificationTemplates(_input: ResetSchoolNotificationTemplatesInput): Promise<SchoolNotificationTemplates> {
    throw new BusinessRuleViolationError(TEMPLATES_REMOVED, 'School notification templates were removed; wording is managed by EDaya')
  }

  async updateSchoolNotificationConfiguration(
    input: UpdateSchoolNotificationConfigurationInput,
  ): Promise<SchoolNotificationTemplates> {
    return this.baseService.atomicExecution.execute(async () => {
      await this.baseService.access.school.assertManageLifecycle()
      this.checkActorSchool(input.schoolId)

      const existing = await this.requireTemplateDocument(input.schoolId)
      if (
        input.expectedUpdatedAt
        && existing.updatedAt.getTime() !== input.expectedUpdatedAt.getTime()
      ) {
        throw new BusinessRuleViolationError(
          'NOTIFICATION_TEMPLATE_DOCUMENT_CONFLICT',
          'Notification settings were updated by another change',
        )
      }

      if (input.phonePolicy) {
        for (const purpose of ['business', 'invitation'] as const) {
          const enabled = purpose === 'business' ? this.baseService.notificationGateway.phoneMethods?.() : this.baseService.invitationDelivery.phoneMethods?.()
          const prior = existing.catalog.phonePolicy?.[purpose]?.allowed ?? (purpose === 'business' || existing.catalog.invitationSmsEnabled ? ['sms'] : [])
          if (input.phonePolicy[purpose].allowed.some(method => !prior.includes(method) && !enabled?.includes(method)))
            throw new BusinessRuleViolationError('method_unavailable', 'Delivery method unavailable for this purpose')
        }
      }
      const patch: SchoolNotificationTemplateDocumentPatch = {
        phonePolicy: input.phonePolicy,
        invitationSmsEnabled: input.invitationSmsEnabled,
        defaultLocale: input.defaultLocale,
      }
      for (const [key, channels] of Object.entries(input.events ?? {}) as Array<[EventNotificationTemplateKey, NotificationEventChannels]>)
        patch[key] = { enable_email: channels.email, enable_push: channels.push, enable_sms: channels.phone }
      return this.saveTemplateDocument(existing, mergeSchoolNotificationTemplateDocument(existing.catalog, patch))
    })
  }

  private async requireTemplateDocument(schoolId: string): Promise<SchoolNotificationTemplates> {
    const existing = await this.repositories.schoolNotificationTemplates.findById(schoolId)
    if (!existing) {
      throw new BusinessRuleViolationError(
        'NOTIFICATION_TEMPLATES_NOT_FOUND',
        `No notification templates for school ${schoolId}`,
      )
    }
    return existing
  }

  private async saveTemplateDocument(
    existing: SchoolNotificationTemplates,
    catalog: SchoolNotificationTemplates['catalog'],
  ): Promise<SchoolNotificationTemplates> {
    const now = new Date()
    const updated = new SchoolNotificationTemplatesEntity({
      ...catalog,
      schoolId: existing.schoolId,
      createdAt: existing.createdAt,
      updatedAt: now,
    })
    const scope = await this.baseService.access.notificationTemplates.assertUpdate(updated, existing)
    await this.repositories.schoolNotificationTemplates.forAccess(scope).save(updated)
    return updated
  }
}
