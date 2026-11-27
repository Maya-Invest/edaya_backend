import type { SchoolNotificationTemplates } from '@edaya/core'
import type { NotificationTemplateKey } from '../../capabilities/notifications/templates/keys'
import type { SchoolNotificationTemplateDocumentPatch } from '../../capabilities/notifications/templates/merge-school-notification-templates'
import type { BaseSchoolService } from '../base-school-service'
import { BusinessRuleViolationError, NOTIFICATION_TEMPLATE_FIELDS, SchoolNotificationTemplates as SchoolNotificationTemplatesEntity } from '@edaya/core'

import { buildDefaultNotificationTemplateDocument } from '../../capabilities/notifications/templates/defaults/manifest'
import { mergeSchoolNotificationTemplateDocument, replaceNotificationTemplateKey } from '../../capabilities/notifications/templates/merge-school-notification-templates'

import { BaseServiceWorkflow } from './base-service-workflow'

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

export class NotificationTemplatesServiceWorkflow extends BaseServiceWorkflow {
  constructor(base: BaseSchoolService) {
    super(base)
  }

  async updateSchoolNotificationTemplates(
    input: UpdateSchoolNotificationTemplatesInput,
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
          'Notification templates were updated by another change',
        )
      }

      const policy = input.phonePolicy ?? input.templates?.phonePolicy
      if (policy) {
        for (const purpose of ['business', 'invitation'] as const) {
          const enabled = purpose === 'business' ? this.baseService.notificationGateway.phoneMethods?.() : this.baseService.invitationDelivery.phoneMethods?.()
          const prior = existing.catalog.phonePolicy?.[purpose]?.allowed ?? (purpose === 'business' || existing.catalog.invitationSmsEnabled ? ['sms'] : [])
          if (policy[purpose].allowed.some(method => !prior.includes(method) && !enabled?.includes(method)))
            throw new BusinessRuleViolationError('method_unavailable', 'Delivery method unavailable for this purpose')
        }
      }
      const catalog = mergeSchoolNotificationTemplateDocument(existing.catalog, {
        ...input.templates,
        phonePolicy: input.phonePolicy ?? input.templates?.phonePolicy,
        invitationSmsEnabled: input.invitationSmsEnabled,
      })
      return this.saveTemplateDocument(existing, catalog)
    })
  }

  async resetSchoolNotificationTemplates(
    input: ResetSchoolNotificationTemplatesInput,
  ): Promise<SchoolNotificationTemplates> {
    return this.baseService.atomicExecution.execute(async () => {
      await this.baseService.access.school.assertManageLifecycle()
      this.checkActorSchool(input.schoolId)

      const existing = await this.requireTemplateDocument(input.schoolId)
      const defaults = await buildDefaultNotificationTemplateDocument()

      const catalog = input.templateKey
        ? replaceNotificationTemplateKey(
            existing.catalog,
            input.templateKey,
            defaults[NOTIFICATION_TEMPLATE_FIELDS[input.templateKey]],
          )
        : { ...defaults, phonePolicy: existing.catalog.phonePolicy, invitationSmsEnabled: existing.catalog.invitationSmsEnabled }

      return this.saveTemplateDocument(existing, catalog)
    })
  }

  private async requireTemplateDocument(schoolId: string): Promise<SchoolNotificationTemplates> {
    const existing = await this.baseService.repositories.schoolNotificationTemplates.findById(schoolId)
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
    await this.baseService.repositories.schoolNotificationTemplates.forAccess(scope).save(updated)
    return updated
  }
}
